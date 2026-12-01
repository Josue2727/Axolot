<#
.SYNOPSIS
    Prueba los instaladores de Axolot instalando de verdad, con una identidad de prueba
    («Axolot Prueba <sufijo>»: otro nombre, otra carpeta y otras claves) que no toca Axolot
    instalado.
.DESCRIPTION
    Arma una portable chica de mentira (dos versiones) y, con axolot-setup.exe, los .msi y los .exe
    de prueba. Después instala, repara, actualiza, baja de versión, desinstala y prueba los casos
    raros (carpeta con espacios y eñes, paquete dañado, el otro instalador ya puesto, instalación
    administrativa, el .exe que reemplaza al .msi), revisando archivos, registro, accesos y lo que
    queda de los datos del usuario.

    Sin -PorMaquina todo es «solo para mí»: no pide permisos ni muestra ventanas (msiexec /qn y
    el .exe con --silencioso).
    -PorMaquina y -Escritorio son para CI (administrador, escritorio de un usuario de prueba).
    Sin -Escritorio, lo del escritorio solo se prueba si está en la unidad de Windows (así nunca
    se crea ni se borra nada en otra unidad).
.PARAMETER Setup
    axolot-setup.exe (el de la compilación).
.PARAMETER Trabajo
    Carpeta temporal para las portables, los .msi y los registros (se vacía al empezar).
.PARAMETER Sufijo
    El nombre de la identidad de prueba.
.PARAMETER PorMaquina
    También «para todos los usuarios» (necesita administrador).
.PARAMETER Escritorio
    También el acceso del escritorio (se ve en el escritorio mientras dura la prueba).
.OUTPUTS
    Código de salida 0 si todo pasó, 1 si algo falló.
#>
param(
    [Parameter(Mandatory)] [string] $Setup,
    [string] $Trabajo = (Join-Path ([IO.Path]::GetTempPath()) 'axolot-probar-instaladores'),
    [string] $Sufijo = 'qa',
    [switch] $PorMaquina,
    [switch] $Escritorio
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = [Text.Encoding]::UTF8

$Setup = (Resolve-Path -LiteralPath $Setup).Path
$script:fallas = [Collections.Generic.List[string]]::new()
$script:pasos = 0
$instalador = New-Object -ComObject WindowsInstaller.Installer

# Lo que usa la identidad de prueba (ver Identidad::prueba en instalador_msi.rs).
$nombre = "Axolot Prueba $Sufijo"
$carpeta = "AxolotPrueba-$Sufijo"
$clave = "Software\AxolotPrueba\$Sufijo"
$claveExe = "Software\Microsoft\Windows\CurrentVersion\Uninstall\AxolotPrueba-$Sufijo"
$dirUsuario = Join-Path $env:LOCALAPPDATA "Programs\$carpeta"
$dirTodos = Join-Path $env:ProgramW6432 $carpeta
# El .exe para el usuario va en %LOCALAPPDATA% (como Axolot desde la 1.0).
$dirExe = Join-Path $env:LOCALAPPDATA $carpeta
$marca = 'todos-los-usuarios.txt'
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) "$nombre.lnk"
$dirEscritorio = [Environment]::GetFolderPath('Desktop')
$lnkEscritorio = Join-Path $dirEscritorio "$nombre.lnk"
# El escritorio solo se toca si está en la unidad de Windows (o con -Escritorio).
$escritorioSeguro = $Escritorio -or ((Split-Path -Qualifier $dirEscritorio) -eq $env:SystemDrive)

function Write-Paso([string] $Texto) { Write-Host "`n== $Texto" }

function Test-Que([bool] $Ok, [string] $Que) {
    $script:pasos++
    if ($Ok) { Write-Host "   ok    $Que" }
    else { $script:fallas.Add($Que); Write-Host "   FAIL  $Que" }
}

function Invoke-Msiexec([string[]] $Argumentos, [string] $Registro) {
    $a = @($Argumentos) + @('/qn', '/norestart', '/l*v', "`"$Registro`"")
    for ($n = 0; ; $n++) {
        $p = Start-Process msiexec.exe -ArgumentList $a -Wait -PassThru -WindowStyle Hidden
        # 1618: hay otra instalación en curso (p. ej. Windows Update); se espera un poco.
        if ($p.ExitCode -ne 1618 -or $n -ge 20) { return $p.ExitCode }
        Start-Sleep -Seconds 15
    }
}

# El .exe sin ventanas (los llamadores siempre pasan --silencioso): argumentos como lista, la
# salida a un registro y el código de salida.
function Invoke-Setup([string] $Exe, [string[]] $Argumentos, [string] $Registro) {
    $si = [Diagnostics.ProcessStartInfo]::new($Exe)
    foreach ($a in $Argumentos) { $si.ArgumentList.Add($a) }
    $si.UseShellExecute = $false
    $si.CreateNoWindow = $true
    $si.RedirectStandardOutput = $true
    $si.RedirectStandardError = $true
    $p = [Diagnostics.Process]::Start($si)
    $out = $p.StandardOutput.ReadToEndAsync()
    $err = $p.StandardError.ReadToEndAsync()
    if (-not $p.WaitForExit(300000)) { $p.Kill(); throw "$Exe did not finish in 5 minutes" }
    $p.WaitForExit()
    Set-Content -LiteralPath $Registro -Value ($out.Result + $err.Result) -Encoding utf8
    $p.ExitCode
}

# Desinstala el .exe como lo haría una herramienta: con QuietUninstallString del registro.
function Invoke-DesinstalarExe([string] $Raiz, [string[]] $Mas, [string] $Registro) {
    $quieta = Get-Valor $Raiz $claveExe 'QuietUninstallString'
    if ($quieta -notmatch '^"([^"]+)"\s*(.*)$') { return -1 }
    $argumentos = @($Matches[2] -split '\s+' | Where-Object { $_ }) + $Mas
    Invoke-Setup $Matches[1] $argumentos $Registro
}

# El desinstalador se borra solo unos segundos después de salir.
function Wait-SinArchivo([string] $Ruta) {
    for ($n = 0; $n -lt 50 -and (Test-Path -LiteralPath $Ruta); $n++) { Start-Sleep -Milliseconds 200 }
    -not (Test-Path -LiteralPath $Ruta)
}

function Get-MsiPropiedad([string] $Msi, [string] $Propiedad) {
    $db = $instalador.OpenDatabase($Msi, 0)
    try {
        $v = $db.OpenView("SELECT ``Value`` FROM ``Property`` WHERE ``Property`` = '$Propiedad'")
        [void]$v.Execute()
        $r = $v.Fetch()
        $valor = if ($r) { $r.StringData(1) } else { $null }
        [void]$v.Close()
        $valor
    } finally {
        [void][Runtime.InteropServices.Marshal]::ReleaseComObject($db)
    }
}

function Get-Relacionados([string] $CodigoActualizacion) {
    $l = $instalador.RelatedProducts($CodigoActualizacion)
    # La coma: siempre una lista, aunque tenga uno o ninguno.
    # Se recorre (y no con Count/Item, que PowerShell 7 a veces no ve en las listas COM).
    , @(if ($l) { foreach ($x in $l) { [string]$x } })
}

# 1 = usuario administrado, 2 = usuario, 4 = máquina; 0 si no está.
function Get-Contexto([string] $Producto) {
    try {
        # Las propiedades de Product no se ven desde PowerShell 7 sin InvokeMember.
        foreach ($p in $instalador.ProductsEx($Producto, '', 7)) {
            return [int][System.__ComObject].InvokeMember('Context', [Reflection.BindingFlags]::GetProperty, $null, $p, $null)
        }
    } catch {}
    0
}

function Get-Valor([string] $Raiz, [string] $Clave, [string] $Nombre) {
    $vista = if ($Raiz -eq 'HKLM') { [Microsoft.Win32.RegistryView]::Registry64 } else { [Microsoft.Win32.RegistryView]::Default }
    $hive = if ($Raiz -eq 'HKLM') { [Microsoft.Win32.RegistryHive]::LocalMachine } else { [Microsoft.Win32.RegistryHive]::CurrentUser }
    $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, $vista)
    try {
        $k = $base.OpenSubKey($Clave)
        if (-not $k) { return $null }
        try { $k.GetValue($Nombre) } finally { $k.Dispose() }
    } finally { $base.Dispose() }
}

function Test-Clave([string] $Raiz, [string] $Clave) {
    $vista = if ($Raiz -eq 'HKLM') { [Microsoft.Win32.RegistryView]::Registry64 } else { [Microsoft.Win32.RegistryView]::Default }
    $hive = if ($Raiz -eq 'HKLM') { [Microsoft.Win32.RegistryHive]::LocalMachine } else { [Microsoft.Win32.RegistryHive]::CurrentUser }
    $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, $vista)
    try { $k = $base.OpenSubKey($Clave); if ($k) { $k.Dispose(); $true } else { $false } } finally { $base.Dispose() }
}

function Get-DestinoAcceso([string] $Lnk) {
    $sh = New-Object -ComObject WScript.Shell
    $sh.CreateShortcut($Lnk).TargetPath
}

function Test-Archivos([string] $Portable, [string] $Destino, [string] $Que) {
    $mal = @()
    Get-ChildItem -LiteralPath $Portable -Recurse -File | ForEach-Object {
        $rel = $_.FullName.Substring($Portable.Length + 1)
        $otro = Join-Path $Destino $rel
        if (-not (Test-Path -LiteralPath $otro)) { $mal += "missing $rel" }
        elseif ((Get-FileHash -LiteralPath $otro).Hash -ne (Get-FileHash -LiteralPath $_.FullName).Hash) { $mal += "different $rel" }
    }
    Test-Que ($mal.Count -eq 0) "$Que$(if ($mal) { ': ' + ($mal -join ', ') })"
}

# Un texto del instalador en todos los idiomas (el .msi usa el de Windows), de locales/*/setup.toml.
function Get-Textos([string] $Clave) {
    $tabla, $nombre = $Clave -split '\.', 2
    Get-ChildItem (Join-Path $PSScriptRoot '..\crates\chiaki-i18n\locales') -Directory | ForEach-Object {
        $en = ''
        foreach ($l in Get-Content -LiteralPath (Join-Path $_.FullName 'setup.toml') -Encoding utf8) {
            if ($l -match '^\[(.+)\]$') { $en = $Matches[1] }
            elseif ($en -eq $tabla -and $l -match "^$nombre = (`".*`")$") { $Matches[1] | ConvertFrom-Json }
        }
    }
}

function Test-Registro([string] $Registro, [string] $Clave, [string] $Que) {
    # Get-Content reconoce el BOM (los registros de msiexec suelen ir en UTF-16).
    $log = if (Test-Path -LiteralPath $Registro) { Get-Content -LiteralPath $Registro -Raw } else { '' }
    $textos = @(Get-Textos $Clave)
    Test-Que ($textos.Count -gt 0 -and [bool]($textos | Where-Object { $log.Contains($_) })) $Que
}

# Quita todo lo de la identidad de prueba (de una corrida anterior o de esta).
function Clear-Prueba([string] $CodigoActualizacion) {
    foreach ($p in Get-Relacionados $CodigoActualizacion) {
        [void](Invoke-Msiexec @('/x', $p) (Join-Path $Trabajo "limpiar-$p.log"))
    }
    foreach ($d in $dirUsuario, $dirExe, (Join-Path $Trabajo 'Carpeta propia ñandú'), (Join-Path $Trabajo 'Carpeta exe ñandú')) {
        if (Test-Path -LiteralPath $d) { Remove-Item -LiteralPath $d -Recurse -Force }
    }
    if (Test-Clave 'HKCU' $claveExe) { Remove-Item -LiteralPath "HKCU:\$claveExe" -Recurse -Force }
    if (Test-Path -LiteralPath $menu) { Remove-Item -LiteralPath $menu -Force }
    if ($PorMaquina) {
        if (Test-Path -LiteralPath $dirTodos) { Remove-Item -LiteralPath $dirTodos -Recurse -Force }
        if (Test-Clave 'HKLM' $claveExe) { Remove-Item -LiteralPath "HKLM:\$claveExe" -Recurse -Force }
    }
}

# ---------------------------------------------------------------------------------------------
# Preparar: dos portables de mentira (1.0.0 y 1.0.1) y sus .msi.
# ---------------------------------------------------------------------------------------------
if (Test-Path -LiteralPath $Trabajo) { Remove-Item -LiteralPath $Trabajo -Recurse -Force }
New-Item -ItemType Directory -Force $Trabajo | Out-Null

function New-Portable([string] $Dir, [string] $Version) {
    # axolot.exe tiene que ser un exe de verdad: Windows no crea accesos a uno que no lo es
    # (aviso 1909). Uno chico de Windows; nunca se abre.
    New-Item -ItemType Directory -Force $Dir | Out-Null
    Copy-Item -LiteralPath (Join-Path $env:SystemRoot 'System32\whoami.exe') (Join-Path $Dir 'axolot.exe')
    $archivos = [ordered]@{
        'ffmpeg.exe'                         = 'ffmpeg ' * 9000
        'SDL3.dll'                           = "sdl $Version " * 3000
        'licenses\sdl3-license'              = 'zlib'
        'assets\mascota\ajolote ñandú.svg'   = '<svg>ñ</svg>'
        'assets\a\b\c\profundo.txt'          = 'hondo'
        'data\README.txt'                    = 'portable'
    }
    if ($Version -eq '1.0.0') { $archivos['solo-en-la-1.0.0.txt'] = 'vieja' }
    else { $archivos['nuevo-en-la-1.0.1.txt'] = 'nueva' }
    foreach ($rel in $archivos.Keys) {
        $ruta = Join-Path $Dir $rel
        New-Item -ItemType Directory -Force (Split-Path $ruta) | Out-Null
        [IO.File]::WriteAllText($ruta, $archivos[$rel])
    }
    New-Item -ItemType File -Force (Join-Path $Dir 'vacio.txt') | Out-Null
}

$p100 = Join-Path $Trabajo 'portable-1.0.0'
$p101 = Join-Path $Trabajo 'portable-1.0.1'
New-Portable $p100 '1.0.0'
New-Portable $p101 '1.0.1'
$m100 = Join-Path $Trabajo 'prueba-1.0.0.msi'
$m101 = Join-Path $Trabajo 'prueba-1.0.1.msi'
foreach ($par in @(@($p100, $m100, '1.0.0'), @($p101, $m101, '1.0.1'))) {
    & $Setup --empaquetar $par[0] --msi $par[1] --msi-prueba $Sufijo --version-msi $par[2] | Out-Host
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $par[1])) { throw "could not build $($par[1])" }
}
$e100 = Join-Path $Trabajo 'prueba-1.0.0.exe'
$e101 = Join-Path $Trabajo 'prueba-1.0.1.exe'
foreach ($par in @(@($p100, $e100), @($p101, $e101))) {
    & $Setup --empaquetar $par[0] --salida $par[1] | Out-Host
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $par[1])) { throw "could not build $($par[1])" }
}
# La actualización liviana (lo que usa el actualizador de la app): sin ffmpeg.exe, que es igual
# en las dos versiones; y una de la 1.0.0 sin su SDL3.dll, que no es la de la 1.0.1.
$l101 = Join-Path $Trabajo 'prueba-1.0.1-ligero.exe'
$l100 = Join-Path $Trabajo 'prueba-1.0.0-ligero.exe'
foreach ($par in @(@($p101, $l101, 'ffmpeg.exe'), @($p100, $l100, 'ffmpeg.exe,SDL3.dll'))) {
    & $Setup --empaquetar $par[0] --ligero $par[1] --reutilizar $par[2] | Out-Host
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $par[1])) { throw "could not build $($par[1])" }
}
$pr = @('--prueba', $Sufijo)
$uc = Get-MsiPropiedad $m100 'UpgradeCode'
$c100 = Get-MsiPropiedad $m100 'ProductCode'
$c101 = Get-MsiPropiedad $m101 'ProductCode'
Test-Que ($c100 -ne $c101) 'each version has its own ProductCode'
Test-Que ($uc -eq (Get-MsiPropiedad $m101 'UpgradeCode')) 'both versions share the UpgradeCode'
Clear-Prueba $uc

# ---------------------------------------------------------------------------------------------
# .msi para el usuario.
# ---------------------------------------------------------------------------------------------
Write-Paso 'msi: install 1.0.0 for the current user (no shortcuts)'
$r = Invoke-Msiexec @('/i', "`"$m100`"", 'SIN_ACCESOS=1') (Join-Path $Trabajo 'msi-1-instalar.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Que ($instalador.ProductState($c100) -eq 5) 'installed'
Test-Que ((Get-Contexto $c100) -eq 2) 'per-user context'
Test-Que ($instalador.ProductInfo($c100, 'VersionString') -eq '1.0.0') 'version 1.0.0'
Test-Que ($instalador.ProductInfo($c100, 'InstallLocation').TrimEnd('\') -eq $dirUsuario) "installed in $dirUsuario"
Test-Archivos $p100 $dirUsuario 'every file installed and equal'
Test-Que (-not (Test-Path (Join-Path $dirUsuario $marca))) 'no all-users mark'
Test-Que ((Get-Valor 'HKCU' $clave 'Version') -eq '1.0.0') 'HKCU version value'
Test-Que (((Get-Valor 'HKCU' $clave 'Carpeta') -as [string]).TrimEnd('\') -eq $dirUsuario) 'HKCU folder value'
Test-Que (-not (Test-Clave 'HKLM' $clave)) 'nothing in HKLM'
Test-Que (-not (Test-Path -LiteralPath $menu)) 'no Start menu shortcut with SIN_ACCESOS'

Write-Paso 'msi: repair puts back a deleted file and keeps the user data'
Set-Content -LiteralPath (Join-Path $dirUsuario 'data\settings.ini') -Value "[ui]`r`ntheme=vice" -NoNewline
Remove-Item -LiteralPath (Join-Path $dirUsuario 'ffmpeg.exe')
$r = Invoke-Msiexec @('/fa', $c100) (Join-Path $Trabajo 'msi-2-reparar.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Archivos $p100 $dirUsuario 'files equal after repair'
Test-Que ((Get-Content -LiteralPath (Join-Path $dirUsuario 'data\settings.ini') -Raw) -eq "[ui]`r`ntheme=vice") 'settings kept'

Write-Paso 'msi: the same package again changes nothing'
$r = Invoke-Msiexec @('/i', "`"$m100`"", 'SIN_ACCESOS=1') (Join-Path $Trabajo 'msi-3-otra-vez.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Que ((Get-Relacionados $uc).Count -eq 1) 'still one product'

Write-Paso 'msi: update to 1.0.1'
$r = Invoke-Msiexec @('/i', "`"$m101`"", 'SIN_ACCESOS=1') (Join-Path $Trabajo 'msi-4-actualizar.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
$rel = Get-Relacionados $uc
Test-Que ($rel.Count -eq 1 -and $rel[0] -eq $c101) 'only 1.0.1 is installed'
Test-Que ($instalador.ProductState($c100) -ne 5) '1.0.0 was removed'
Test-Archivos $p101 $dirUsuario '1.0.1 files installed'
Test-Que (-not (Test-Path (Join-Path $dirUsuario 'solo-en-la-1.0.0.txt'))) 'a file that left in 1.0.1 is gone'
Test-Que ((Get-Content -LiteralPath (Join-Path $dirUsuario 'data\settings.ini') -Raw) -eq "[ui]`r`ntheme=vice") 'settings kept after update'
Test-Que ((Get-Valor 'HKCU' $clave 'Version') -eq '1.0.1') 'HKCU version updated'

Write-Paso 'msi: going back to 1.0.0 is refused'
$r = Invoke-Msiexec @('/i', "`"$m100`"", 'SIN_ACCESOS=1') (Join-Path $Trabajo 'msi-5-bajar.log')
Test-Que ($r -eq 1603) "exit code 1603 (got $r)"
Test-Registro (Join-Path $Trabajo 'msi-5-bajar.log') 'msi.newer_installed' 'the log explains a newer version is installed'
Test-Que ($instalador.ProductState($c101) -eq 5) '1.0.1 still installed'

Write-Paso 'msi: uninstall keeps the user data'
$r = Invoke-Msiexec @('/x', $c101) (Join-Path $Trabajo 'msi-6-quitar.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Que ((Get-Relacionados $uc).Count -eq 0) 'nothing installed'
Test-Que (-not (Test-Path (Join-Path $dirUsuario 'axolot.exe'))) 'program files removed'
Test-Que (-not (Test-Path (Join-Path $dirUsuario 'assets'))) 'empty folders removed'
Test-Que (Test-Path (Join-Path $dirUsuario 'data\settings.ini')) 'settings kept'
Test-Que (-not (Test-Clave 'HKCU' $clave)) 'HKCU key removed'

Write-Paso 'msi: installing over the data left behind keeps it'
$r = Invoke-Msiexec @('/i', "`"$m101`"", 'SIN_ACCESOS=1') (Join-Path $Trabajo 'msi-7-reinstalar.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Que ((Get-Content -LiteralPath (Join-Path $dirUsuario 'data\settings.ini') -Raw) -eq "[ui]`r`ntheme=vice") 'settings kept'
Test-Que ((Invoke-Msiexec @('/x', $c101) (Join-Path $Trabajo 'msi-7-quitar.log')) -eq 0) 'uninstall'
Remove-Item -LiteralPath $dirUsuario -Recurse -Force

Write-Paso 'msi: own folder with spaces and ñ, kept by the update'
$propia = Join-Path $Trabajo 'Carpeta propia ñandú'
$r = Invoke-Msiexec @('/i', "`"$m100`"", 'SIN_ACCESOS=1', "INSTALLDIR=`"$propia\`"") (Join-Path $Trabajo 'msi-8-carpeta.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Archivos $p100 $propia "installed in $propia"
# El idioma de las pantallas es el de la interfaz de Windows (la DLL de la acción, en 64 bits).
Add-Type -Namespace AxolotPrueba -Name Idioma -MemberDefinition '[DllImport("kernel32.dll")] public static extern ushort GetUserDefaultUILanguage();'
$registro = Get-Content -LiteralPath (Join-Path $Trabajo 'msi-8-carpeta.log') -Raw
$ui = [AxolotPrueba.Idioma]::GetUserDefaultUILanguage()
Test-Que ($registro -match "Property\(S\): AX_LANGID_UI = $ui\r?\n") "AX_LANGID_UI = GetUserDefaultUILanguage ($ui)"
Test-Que ($registro -match "64bit Impersonated custom action server") 'the language DLL ran in the 64-bit custom action server'
$r = Invoke-Msiexec @('/fa', $c100) (Join-Path $Trabajo 'msi-8-reparar.log')
Test-Que ($r -eq 0) "repair: exit code 0 (got $r)"
Test-Que (-not (Test-Path (Join-Path $dirUsuario 'axolot.exe'))) 'the repair stayed in the own folder'
$r = Invoke-Msiexec @('/i', "`"$m101`"", 'SIN_ACCESOS=1') (Join-Path $Trabajo 'msi-8-actualizar.log')
Test-Que ($r -eq 0) "update: exit code 0 (got $r)"
Test-Archivos $p101 $propia 'the update went to the same folder'
Test-Que (-not (Test-Path (Join-Path $dirUsuario 'axolot.exe'))) 'nothing in the default folder'
Test-Que ((Invoke-Msiexec @('/x', $c101) (Join-Path $Trabajo 'msi-8-quitar.log')) -eq 0) 'uninstall'
Test-Que (-not (Test-Path -LiteralPath $propia)) 'the uninstall removed the own folder (it was remembered)'
Test-Que (-not (Test-Path "HKCU:\$clave")) 'registry key removed'

Write-Paso 'msi: Start menu shortcut'
$r = Invoke-Msiexec @('/i', "`"$m100`"", 'DESKTOP_SHORTCUT=""', 'SIN_ACCESOS=0') (Join-Path $Trabajo 'msi-9-accesos.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Que (Test-Path -LiteralPath $menu) 'Start menu shortcut (SIN_ACCESOS=0 means with shortcuts)'
Test-Que ((Test-Path -LiteralPath $menu) -and (Get-DestinoAcceso $menu) -eq (Join-Path $dirUsuario 'axolot.exe')) 'it points to axolot.exe'
Test-Que (-not (Test-Path -LiteralPath $lnkEscritorio)) 'no desktop shortcut'
$r = Invoke-Msiexec @('/i', "`"$m101`"", 'DESKTOP_SHORTCUT=""') (Join-Path $Trabajo 'msi-9-actualizar.log')
Test-Que ($r -eq 0) "update: exit code 0 (got $r)"
Test-Que (Test-Path -LiteralPath $menu) 'Start menu shortcut still there'
Test-Que ((Invoke-Msiexec @('/x', $c101) (Join-Path $Trabajo 'msi-9-quitar.log')) -eq 0) 'uninstall'
Test-Que (-not (Test-Path -LiteralPath $menu)) 'Start menu shortcut removed'
if ($escritorioSeguro) {
    Write-Paso 'msi: desktop shortcut, and the choice is remembered by the update'
    $r = Invoke-Msiexec @('/i', "`"$m100`"", 'DESKTOP_SHORTCUT=0') (Join-Path $Trabajo 'msi-9-sin-escritorio.log')
    Test-Que ($r -eq 0 -and -not (Test-Path -LiteralPath $lnkEscritorio)) 'DESKTOP_SHORTCUT=0 means no desktop shortcut'
    $r = Invoke-Msiexec @('/i', "`"$m101`"") (Join-Path $Trabajo 'msi-9-sin-escritorio-act.log')
    Test-Que ($r -eq 0 -and -not (Test-Path -LiteralPath $lnkEscritorio)) 'the update does not add it back'
    Test-Que ((Invoke-Msiexec @('/x', $c101) (Join-Path $Trabajo 'msi-9-sin-escritorio-quitar.log')) -eq 0) 'uninstall'
    $r = Invoke-Msiexec @('/i', "`"$m100`"") (Join-Path $Trabajo 'msi-9-escritorio.log')
    Test-Que ($r -eq 0 -and (Test-Path -LiteralPath $lnkEscritorio)) 'desktop shortcut by default'
    $r = Invoke-Msiexec @('/i', "`"$m101`"") (Join-Path $Trabajo 'msi-9-escritorio-act.log')
    Test-Que ($r -eq 0 -and (Test-Path -LiteralPath $lnkEscritorio)) 'kept by the update'
    Test-Que ((Invoke-Msiexec @('/x', $c101) (Join-Path $Trabajo 'msi-9-escritorio-quitar.log')) -eq 0) 'uninstall'
    Test-Que (-not (Test-Path -LiteralPath $lnkEscritorio)) 'desktop shortcut removed'
} else {
    Write-Host "   skip  desktop shortcut checks: the desktop is not on $env:SystemDrive (use -Escritorio)"
}
if (Test-Path -LiteralPath $dirUsuario) { Remove-Item -LiteralPath $dirUsuario -Recurse -Force }

Write-Paso 'msi: refused when the .exe installer already installed it'
New-Item -Force "HKCU:\$claveExe" | Out-Null
New-ItemProperty -LiteralPath "HKCU:\$claveExe" -Name UninstallString -Value 'x.exe --desinstalar' -Force | Out-Null
$r = Invoke-Msiexec @('/i', "`"$m100`"", 'SIN_ACCESOS=1') (Join-Path $Trabajo 'msi-10-exe.log')
Test-Que ($r -eq 1603) "exit code 1603 (got $r)"
Test-Registro (Join-Path $Trabajo 'msi-10-exe.log') 'msi.exe_installed' 'the log says why'
Test-Que ((Get-Relacionados $uc).Count -eq 0) 'nothing installed'
Remove-Item -LiteralPath "HKCU:\$claveExe" -Recurse -Force

Write-Paso 'msi: a cut .msi fails cleanly'
$cortado = Join-Path $Trabajo 'cortado.msi'
$bytes = [IO.File]::ReadAllBytes($m100)
[IO.File]::WriteAllBytes($cortado, $bytes[0..([int]($bytes.Length / 2))])
$r = Invoke-Msiexec @('/i', "`"$cortado`"") (Join-Path $Trabajo 'msi-11-cortado.log')
Test-Que ($r -eq 1620) "exit code 1620 (got $r)"
Test-Que ((Get-Relacionados $uc).Count -eq 0) 'nothing installed'

Write-Paso 'msi: administrative install (msiexec /a) only copies the files'
$admin = Join-Path $Trabajo 'admin'
$r = Invoke-Msiexec @('/a', "`"$m101`"", "TARGETDIR=`"$admin`"") (Join-Path $Trabajo 'msi-12-admin.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
$exe = Get-ChildItem -LiteralPath $admin -Recurse -Filter axolot.exe -ErrorAction SilentlyContinue | Select-Object -First 1
Test-Que ([bool]$exe) 'axolot.exe in the administrative image'
if ($exe) { Test-Archivos $p101 $exe.DirectoryName 'every file in the administrative image' }
Test-Que ((Get-Relacionados $uc).Count -eq 0) 'nothing installed'

# ---------------------------------------------------------------------------------------------
# .exe para el usuario (siempre --silencioso: sin ventanas).
# ---------------------------------------------------------------------------------------------
$desExe = Join-Path $dirExe 'desinstalar.exe'

Write-Paso 'exe: without a package it installs nothing'
$r = Invoke-Setup $Setup (@('--silencioso', '--sin-accesos') + $pr) (Join-Path $Trabajo 'exe-0-sin-paquete.log')
Test-Que ($r -eq 1) "exit code 1 (got $r)"
Test-Que ((Get-Content -LiteralPath (Join-Path $Trabajo 'exe-0-sin-paquete.log') -Raw).Contains('no package')) 'the output says why'
Test-Que (-not (Test-Path -LiteralPath $dirExe)) 'nothing installed'

Write-Paso 'exe: a damaged package fails cleanly'
$danado = Join-Path $Trabajo 'danado.exe'
$bytes = [IO.File]::ReadAllBytes($e101)
# Un byte del paquete comprimido (antes del pie de 40 bytes).
$bytes[$bytes.Length - 60] = $bytes[$bytes.Length - 60] -bxor 0xFF
[IO.File]::WriteAllBytes($danado, $bytes)
$r = Invoke-Setup $danado (@('--silencioso', '--sin-accesos') + $pr) (Join-Path $Trabajo 'exe-0-danado.log')
Test-Que ($r -eq 1) "exit code 1 (got $r)"
Test-Que (-not (Test-Path -LiteralPath $dirExe)) 'no folder left behind'
Test-Que (-not (Test-Clave 'HKCU' $claveExe)) 'nothing registered'

Write-Paso 'exe: silent install 1.0.0 for the current user (no shortcuts)'
$r = Invoke-Setup $e100 (@('--silencioso', '--sin-accesos') + $pr) (Join-Path $Trabajo 'exe-1-instalar.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Archivos $p100 $dirExe "every file installed in $dirExe and equal"
Test-Que (Test-Path -LiteralPath $desExe) 'the uninstaller is next to axolot.exe'
Test-Que (-not (Test-Path (Join-Path $dirExe $marca))) 'no all-users mark'
Test-Que ((Get-Valor 'HKCU' $claveExe 'DisplayName') -eq $nombre) 'in Installed apps (HKCU)'
Test-Que (((Get-Valor 'HKCU' $claveExe 'InstallLocation') -as [string]) -eq $dirExe) 'install location'
$quieta = (Get-Valor 'HKCU' $claveExe 'QuietUninstallString') -as [string]
Test-Que ($quieta -and $quieta.Contains("`"$desExe`"") -and $quieta.Contains('--silencioso') -and $quieta.Contains("--prueba $Sufijo")) "quiet uninstall string ($quieta)"
Test-Que (-not (Test-Clave 'HKLM' $claveExe)) 'nothing in HKLM'
Test-Que (-not (Test-Path -LiteralPath $menu)) 'no Start menu shortcut with --sin-accesos'

Write-Paso 'exe: update to 1.0.1 keeps the user data and removes the files that left'
Set-Content -LiteralPath (Join-Path $dirExe 'data\settings.ini') -Value "[ui]`r`ntheme=vice" -NoNewline
$r = Invoke-Setup $e101 (@('--silencioso', '--sin-accesos') + $pr) (Join-Path $Trabajo 'exe-2-actualizar.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Archivos $p101 $dirExe '1.0.1 files installed'
Test-Que (-not (Test-Path (Join-Path $dirExe 'solo-en-la-1.0.0.txt'))) 'a file that left in 1.0.1 is gone'
Test-Que ((Get-Content -LiteralPath (Join-Path $dirExe 'data\settings.ini') -Raw) -eq "[ui]`r`ntheme=vice") 'settings kept'

Write-Paso 'exe: the light update reuses the installed ffmpeg.exe'
$r = Invoke-Setup $l101 (@('--silencioso', '--sin-accesos') + $pr) (Join-Path $Trabajo 'exe-2b-ligero.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Archivos $p101 $dirExe '1.0.1 files installed with the light update'
Test-Que ((Get-Content -LiteralPath (Join-Path $dirExe 'data\settings.ini') -Raw) -eq "[ui]`r`ntheme=vice") 'settings kept'
Test-Que ((Get-Content -LiteralPath (Join-Path $dirExe 'instalado.txt')) -contains 'ffmpeg.exe') 'ffmpeg.exe still in the installed list'

Write-Paso 'exe: the light update with another SDL3.dll exits with code 4 and touches nothing'
$antes = (Get-ChildItem -LiteralPath $dirExe -Recurse -File | ForEach-Object { "$($_.FullName)|$((Get-FileHash $_.FullName).Hash)" }) -join "`n"
$r = Invoke-Setup $l100 (@('--silencioso', '--sin-accesos') + $pr) (Join-Path $Trabajo 'exe-2c-ligero-otra.log')
Test-Que ($r -eq 4) "exit code 4 (got $r)"
Test-Que ((Get-Content -LiteralPath (Join-Path $Trabajo 'exe-2c-ligero-otra.log') -Raw).Contains('SDL3.dll is not the same')) 'the output says why'
$despues = (Get-ChildItem -LiteralPath $dirExe -Recurse -File | ForEach-Object { "$($_.FullName)|$((Get-FileHash $_.FullName).Hash)" }) -join "`n"
Test-Que ($antes -eq $despues) 'nothing changed'

Write-Paso 'exe: the light update without ffmpeg.exe exits with code 4'
$ff = Join-Path $dirExe 'ffmpeg.exe'
$guardado = Join-Path $Trabajo 'ffmpeg-guardado.exe'
Move-Item -LiteralPath $ff $guardado
$r = Invoke-Setup $l101 (@('--silencioso', '--sin-accesos') + $pr) (Join-Path $Trabajo 'exe-2d-ligero-falta.log')
Test-Que ($r -eq 4) "exit code 4 (got $r)"
Test-Que ((Get-Content -LiteralPath (Join-Path $Trabajo 'exe-2d-ligero-falta.log') -Raw).Contains('ffmpeg.exe is not installed')) 'the output says why'
Test-Que (-not (Test-Path -LiteralPath $ff)) 'it did not put anything'
Move-Item -LiteralPath $guardado $ff

Write-Paso 'exe: Start menu shortcut'
$r = Invoke-Setup $e101 (@('--silencioso', '--sin-escritorio') + $pr) (Join-Path $Trabajo 'exe-3-accesos.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Que (Test-Path -LiteralPath $menu) 'Start menu shortcut'
Test-Que ((Test-Path -LiteralPath $menu) -and (Get-DestinoAcceso $menu) -eq (Join-Path $dirExe 'axolot.exe')) 'it points to axolot.exe'
Test-Que (-not (Test-Path -LiteralPath $lnkEscritorio)) 'no desktop shortcut with --sin-escritorio'

Write-Paso 'exe: the report the elevated copy writes (--informe)'
$informe = Join-Path $Trabajo 'informe.txt'
$r = Invoke-Setup $e101 (@('--silencioso', '--sin-escritorio', '--informe', $informe) + $pr) (Join-Path $Trabajo 'exe-4-informe.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
$texto = if (Test-Path -LiteralPath $informe) { (Get-Content -LiteralPath $informe -Raw).Trim() } else { '' }
Test-Que ($texto -match '^hecho [01]$') "the report says it is done ($texto)"
Test-Que (-not (Test-Path -LiteralPath "$informe.tmp")) 'no half-written report left'

Write-Paso 'exe: for all users is refused while it is installed for the current user'
$r = Invoke-Setup $e101 (@('--silencioso', '--todos', '--sin-accesos') + $pr) (Join-Path $Trabajo 'exe-5-todos.log')
Test-Que ($r -eq 1) "exit code 1 (got $r)"
Test-Que ((Get-Content -LiteralPath (Join-Path $Trabajo 'exe-5-todos.log') -Raw).Contains('only for the current user')) 'the output says why'
Test-Que (Test-Path (Join-Path $dirExe 'axolot.exe')) 'still installed for the user'
Test-Que (-not (Test-Path -LiteralPath $dirTodos)) 'nothing in Program Files'

Write-Paso 'exe: the .msi refuses to install over it'
$r = Invoke-Msiexec @('/i', "`"$m101`"", 'SIN_ACCESOS=1') (Join-Path $Trabajo 'exe-6-msi.log')
Test-Que ($r -eq 1603) "exit code 1603 (got $r)"
Test-Que ((Get-Relacionados $uc).Count -eq 0) 'no .msi installed'
Test-Archivos $p101 $dirExe 'the .exe install is untouched'

Write-Paso 'exe: silent uninstall keeps the user data and deletes the uninstaller'
$r = Invoke-DesinstalarExe 'HKCU' @() (Join-Path $Trabajo 'exe-7-quitar.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Que (-not (Test-Path (Join-Path $dirExe 'axolot.exe'))) 'program files removed'
Test-Que (-not (Test-Path (Join-Path $dirExe 'assets'))) 'empty folders removed'
Test-Que (-not (Test-Path -LiteralPath $menu)) 'Start menu shortcut removed'
Test-Que (-not (Test-Clave 'HKCU' $claveExe)) 'removed from Installed apps'
Test-Que ((Get-Content -LiteralPath (Join-Path $dirExe 'data\settings.ini') -Raw) -eq "[ui]`r`ntheme=vice") 'settings kept'
Test-Que (Wait-SinArchivo $desExe) 'the uninstaller deleted itself'
Test-Que (((@(Get-ChildItem -LiteralPath $dirExe -Force).Name) -join ',') -eq 'data') 'only data\ is left'

Write-Paso 'exe: installing over the data left behind keeps it; uninstall with --borrar-datos removes all'
$r = Invoke-Setup $e101 (@('--silencioso', '--sin-accesos') + $pr) (Join-Path $Trabajo 'exe-8-reinstalar.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Que ((Get-Content -LiteralPath (Join-Path $dirExe 'data\settings.ini') -Raw) -eq "[ui]`r`ntheme=vice") 'settings kept'
$r = Invoke-DesinstalarExe 'HKCU' @('--borrar-datos') (Join-Path $Trabajo 'exe-8-quitar.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Que (Wait-SinArchivo $dirExe) 'the whole folder is gone'

Write-Paso 'exe: own folder with spaces and ñ, kept by the update'
$propiaExe = Join-Path $Trabajo 'Carpeta exe ñandú'
$r = Invoke-Setup $e100 (@('--silencioso', '--sin-accesos', '--destino', $propiaExe) + $pr) (Join-Path $Trabajo 'exe-9-carpeta.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Archivos $p100 $propiaExe "installed in $propiaExe"
$r = Invoke-Setup $e101 (@('--silencioso', '--sin-accesos') + $pr) (Join-Path $Trabajo 'exe-9-actualizar.log')
Test-Que ($r -eq 0) "update: exit code 0 (got $r)"
Test-Archivos $p101 $propiaExe 'the update went to the same folder'
Test-Que (-not (Test-Path -LiteralPath $dirExe)) 'nothing in the default folder'
Test-Que ((Invoke-DesinstalarExe 'HKCU' @() (Join-Path $Trabajo 'exe-9-quitar.log')) -eq 0) 'uninstall'
Test-Que (-not (Test-Path (Join-Path $propiaExe 'axolot.exe'))) 'removed from that folder'

Write-Paso 'exe: replaces the .msi, in its folder and with its data'
$r = Invoke-Msiexec @('/i', "`"$m100`"", 'SIN_ACCESOS=1') (Join-Path $Trabajo 'exe-10-msi.log')
Test-Que ($r -eq 0) "msi install: exit code 0 (got $r)"
Set-Content -LiteralPath (Join-Path $dirUsuario 'data\settings.ini') -Value "[ui]`r`ntheme=msi" -NoNewline
$r = Invoke-Setup $e101 (@('--silencioso', '--sin-accesos') + $pr) (Join-Path $Trabajo 'exe-10-reemplazar.log')
Test-Que ($r -eq 0) "exit code 0 (got $r)"
Test-Que ((Get-Relacionados $uc).Count -eq 0) 'the .msi was removed'
Test-Archivos $p101 $dirUsuario 'installed in the .msi folder'
Test-Que ((Get-Content -LiteralPath (Join-Path $dirUsuario 'data\settings.ini') -Raw) -eq "[ui]`r`ntheme=msi") 'settings kept'
Test-Que ((Get-Valor 'HKCU' $claveExe 'DisplayName') -eq $nombre) 'now the .exe is in Installed apps'
Test-Que (-not (Test-Clave 'HKCU' $clave)) 'the .msi registry key is gone'
Test-Que ((Invoke-DesinstalarExe 'HKCU' @('--borrar-datos') (Join-Path $Trabajo 'exe-10-quitar.log')) -eq 0) 'uninstall'
Test-Que (Wait-SinArchivo $dirUsuario) 'nothing left'

# ---------------------------------------------------------------------------------------------
# .msi para todos los usuarios (CI: administrador).
# ---------------------------------------------------------------------------------------------
if ($PorMaquina) {
    Write-Paso 'msi: install 1.0.0 for all users'
    $r = Invoke-Msiexec @('/i', "`"$m100`"", 'MSIINSTALLPERUSER=""', 'SIN_ACCESOS=1') (Join-Path $Trabajo 'msi-20-todos.log')
    Test-Que ($r -eq 0) "exit code 0 (got $r)"
    Test-Que ((Get-Contexto $c100) -eq 4) 'per-machine context'
    Test-Que ($instalador.ProductInfo($c100, 'InstallLocation').TrimEnd('\') -eq $dirTodos) "installed in $dirTodos"
    Test-Que (Test-Path (Join-Path $dirTodos 'axolot.exe')) 'axolot.exe there'
    Test-Que (Test-Path (Join-Path $dirTodos $marca)) 'all-users mark'
    Test-Que (-not (Test-Path (Join-Path $dirTodos 'data'))) 'no data folder next to the exe'
    Test-Que ((Get-Valor 'HKLM' $clave 'Version') -eq '1.0.0') 'HKLM version value'
    Test-Que (-not (Test-Clave 'HKCU' $clave)) 'nothing in HKCU'

    Write-Paso 'msi: an update for the current user only is refused'
    $r = Invoke-Msiexec @('/i', "`"$m101`"", 'SIN_ACCESOS=1') (Join-Path $Trabajo 'msi-21-mezcla.log')
    Test-Que ($r -eq 1603) "exit code 1603 (got $r)"
    Test-Registro (Join-Path $Trabajo 'msi-21-mezcla.log') 'msi.installed_for_all' 'the log says why'
    Test-Que ($instalador.ProductState($c100) -eq 5) '1.0.0 still installed'

    Write-Paso 'msi: update for all users'
    $r = Invoke-Msiexec @('/i', "`"$m101`"", 'MSIINSTALLPERUSER=""', 'SIN_ACCESOS=1') (Join-Path $Trabajo 'msi-22-act.log')
    Test-Que ($r -eq 0) "exit code 0 (got $r)"
    $rel = Get-Relacionados $uc
    Test-Que ($rel.Count -eq 1 -and $rel[0] -eq $c101 -and (Get-Contexto $c101) -eq 4) 'only 1.0.1, for all users'
    Test-Que (Test-Path (Join-Path $dirTodos 'nuevo-en-la-1.0.1.txt')) '1.0.1 files'

    Write-Paso 'msi: uninstall for all users'
    $r = Invoke-Msiexec @('/x', $c101) (Join-Path $Trabajo 'msi-23-quitar.log')
    Test-Que ($r -eq 0) "exit code 0 (got $r)"
    Test-Que (-not (Test-Path $dirTodos)) 'Program Files folder removed'
    Test-Que (-not (Test-Clave 'HKLM' $clave)) 'HKLM key removed'

    Write-Paso 'msi: installed for the user, an all-users update is refused'
    Test-Que ((Invoke-Msiexec @('/i', "`"$m100`"", 'SIN_ACCESOS=1') (Join-Path $Trabajo 'msi-24-usuario.log')) -eq 0) 'install for the user'
    $r = Invoke-Msiexec @('/i', "`"$m101`"", 'ALLUSERS=1', 'SIN_ACCESOS=1') (Join-Path $Trabajo 'msi-24-mezcla.log')
    Test-Que ($r -eq 1603) "exit code 1603 (got $r)"
    Test-Registro (Join-Path $Trabajo 'msi-24-mezcla.log') 'msi.installed_for_me' 'the log says why'
    Test-Que ((Invoke-Msiexec @('/x', $c100) (Join-Path $Trabajo 'msi-24-quitar.log')) -eq 0) 'uninstall'

    if ($Escritorio) {
        Write-Paso 'msi: all-users shortcuts go to the common Start menu and the public desktop'
        $r = Invoke-Msiexec @('/i', "`"$m100`"", 'ALLUSERS=1') (Join-Path $Trabajo 'msi-25-accesos.log')
        Test-Que ($r -eq 0) "exit code 0 (got $r)"
        $menuTodos = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) "$nombre.lnk"
        $escritorioTodos = Join-Path ([Environment]::GetFolderPath('CommonDesktopDirectory')) "$nombre.lnk"
        Test-Que (Test-Path -LiteralPath $menuTodos) 'common Start menu'
        Test-Que (Test-Path -LiteralPath $escritorioTodos) 'public desktop'
        Test-Que ((Invoke-Msiexec @('/x', $c100) (Join-Path $Trabajo 'msi-25-quitar.log')) -eq 0) 'uninstall'
        Test-Que (-not (Test-Path -LiteralPath $menuTodos) -and -not (Test-Path -LiteralPath $escritorioTodos)) 'shortcuts removed'
    }

    Write-Paso 'exe: silent install 1.0.0 for all users'
    $r = Invoke-Setup $e100 (@('--silencioso', '--todos', '--sin-accesos') + $pr) (Join-Path $Trabajo 'exe-20-todos.log')
    Test-Que ($r -eq 0) "exit code 0 (got $r)"
    Test-Que (Test-Path (Join-Path $dirTodos 'axolot.exe')) "installed in $dirTodos"
    Test-Que (Test-Path (Join-Path $dirTodos $marca)) 'all-users mark'
    Test-Que (-not (Test-Path (Join-Path $dirTodos 'data'))) 'no data folder next to the exe'
    Test-Que ((Get-Valor 'HKLM' $claveExe 'DisplayName') -eq $nombre) 'in Installed apps (HKLM)'
    Test-Que (-not (Test-Clave 'HKCU' $claveExe)) 'nothing in HKCU'

    Write-Paso 'exe: an update without --todos stays for all users'
    $r = Invoke-Setup $e101 (@('--silencioso', '--sin-accesos') + $pr) (Join-Path $Trabajo 'exe-21-act.log')
    Test-Que ($r -eq 0) "exit code 0 (got $r)"
    Test-Que (Test-Path (Join-Path $dirTodos 'nuevo-en-la-1.0.1.txt')) '1.0.1 files'
    Test-Que (-not (Test-Path (Join-Path $dirTodos 'solo-en-la-1.0.0.txt'))) 'a file that left in 1.0.1 is gone'
    Test-Que (-not (Test-Path -LiteralPath $dirExe)) 'nothing for the user'

    Write-Paso 'exe: the elevated copy (--todos --informe)'
    $informe = Join-Path $Trabajo 'informe-todos.txt'
    $r = Invoke-Setup $e101 (@('--silencioso', '--todos', '--sin-accesos', '--destino', $dirTodos, '--informe', $informe) + $pr) (Join-Path $Trabajo 'exe-22-informe.log')
    Test-Que ($r -eq 0) "exit code 0 (got $r)"
    Test-Que ((Test-Path -LiteralPath $informe) -and (Get-Content -LiteralPath $informe -Raw).Trim() -match '^hecho [01]$') 'the report says it is done'

    Write-Paso 'exe: uninstall for all users'
    $r = Invoke-DesinstalarExe 'HKLM' @() (Join-Path $Trabajo 'exe-23-quitar.log')
    Test-Que ($r -eq 0) "exit code 0 (got $r)"
    Test-Que (-not (Test-Clave 'HKLM' $claveExe)) 'removed from Installed apps'
    Test-Que (Wait-SinArchivo $dirTodos) 'Program Files folder removed'

    if ($Escritorio) {
        Write-Paso 'exe: all-users shortcuts go to the common Start menu and the public desktop'
        $r = Invoke-Setup $e100 (@('--silencioso', '--todos', '--escritorio') + $pr) (Join-Path $Trabajo 'exe-24-accesos.log')
        Test-Que ($r -eq 0) "exit code 0 (got $r)"
        $menuTodos = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) "$nombre.lnk"
        $escritorioTodos = Join-Path ([Environment]::GetFolderPath('CommonDesktopDirectory')) "$nombre.lnk"
        Test-Que (Test-Path -LiteralPath $menuTodos) 'common Start menu'
        Test-Que (Test-Path -LiteralPath $escritorioTodos) 'public desktop'
        Test-Que ((Invoke-DesinstalarExe 'HKLM' @() (Join-Path $Trabajo 'exe-24-quitar.log')) -eq 0) 'uninstall'
        Test-Que (-not (Test-Path -LiteralPath $menuTodos) -and -not (Test-Path -LiteralPath $escritorioTodos)) 'shortcuts removed'
    }
}

# ---------------------------------------------------------------------------------------------
Clear-Prueba $uc
Write-Host ''
if ($script:fallas.Count) {
    Write-Host "probar-instaladores: $($script:fallas.Count) of $($script:pasos) checks FAILED:"
    $script:fallas | ForEach-Object { Write-Host "   - $_" }
    Write-Host "logs in $Trabajo"
    exit 1
}
Write-Host "probar-instaladores: all $($script:pasos) checks passed (logs in $Trabajo)"
exit 0
