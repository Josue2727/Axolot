<#
.SYNOPSIS
    Valida un .msi con las ICE de Microsoft (las mismas de MsiVal2 y Orca), sin instalar nada.
.DESCRIPTION
    MsiVal2.exe necesita registrar evalcom2.dll como administrador. Esto hace lo mismo que él por
    dentro y sin permisos: copia el .msi, le mezcla darice.cub, lo abre como paquete y corre solo
    _ICESequence, juntando los mensajes de cada ICE. No instala ni escribe nada en el sistema.

    darice.cub viene en el SDK de Windows (MsiVal2-x86_en-us.msi). Si no se pasa -Cub, se busca
    en el SDK y se saca con una instalación administrativa (msiexec /a: solo copia archivos).
.PARAMETER Msi
    El .msi a validar (no se modifica).
.PARAMETER Cub
    darice.cub (opcional).
.PARAMETER Ignorar
    ICE que no cuentan como error: una entera (ICE61, si se quiere permitir la misma versión) o
    solo para una fila, con su última clave (ICE57/AxMenu).
.OUTPUTS
    Código de salida 0 si no hay errores; 1 si hay; 2 si no se pudo validar.
#>
param(
    [Parameter(Mandatory)] [string] $Msi,
    [string] $Cub,
    [string[]] $Ignorar = @()
)
$ErrorActionPreference = 'Stop'
# Con pwsh -File la lista llega como un solo texto: «ICE61,ICE57/AxMenu».
$Ignorar = @($Ignorar | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })

if (-not ('AxolotIce' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public static class AxolotIce {
    delegate int Manejador(IntPtr contexto, uint tipo, [MarshalAs(UnmanagedType.LPWStr)] string mensaje);

    [DllImport("msi.dll", CharSet = CharSet.Unicode)]
    static extern uint MsiOpenDatabaseW(string ruta, IntPtr modo, out IntPtr db);
    [DllImport("msi.dll", CharSet = CharSet.Unicode)]
    static extern uint MsiDatabaseMergeW(IntPtr db, IntPtr otra, string tablaErrores);
    [DllImport("msi.dll")]
    static extern uint MsiDatabaseCommit(IntPtr db);
    [DllImport("msi.dll", CharSet = CharSet.Unicode)]
    static extern uint MsiDatabaseOpenViewW(IntPtr db, string sql, out IntPtr vista);
    [DllImport("msi.dll")]
    static extern uint MsiViewExecute(IntPtr vista, IntPtr registro);
    [DllImport("msi.dll")]
    static extern uint MsiCloseHandle(IntPtr h);
    [DllImport("msi.dll", CharSet = CharSet.Unicode)]
    static extern uint MsiOpenPackageExW(string ruta, uint opciones, out IntPtr paquete);
    [DllImport("msi.dll", CharSet = CharSet.Unicode)]
    static extern Manejador MsiSetExternalUIW(Manejador m, uint filtro, IntPtr contexto);
    [DllImport("msi.dll")]
    static extern int MsiSetInternalUI(int nivel, IntPtr ventana);
    [DllImport("msi.dll", CharSet = CharSet.Unicode)]
    static extern uint MsiSequenceW(IntPtr paquete, string tabla, int modo);

    static List<string> mensajes;
    static Manejador guardado;

    static int Recibir(IntPtr contexto, uint tipo, string mensaje) {
        // INSTALLMESSAGE_USER (0x03000000): ahí llegan los de las ICE.
        if ((tipo & 0xFF000000) == 0x03000000 && mensaje != null) {
            mensajes.Add(mensaje);
            return 1;
        }
        return 0;
    }

    static void Ok(uint r, string que) {
        if (r != 0) throw new Exception(que + " failed: " + r);
    }

    public static string[] Validar(string copia, string cub) {
        mensajes = new List<string>();
        IntPtr db, otra, paquete;
        // MSIDBOPEN_TRANSACT = 1, MSIDBOPEN_READONLY = 0.
        Ok(MsiOpenDatabaseW(copia, (IntPtr)1, out db), "MsiOpenDatabase");
        try {
            Ok(MsiOpenDatabaseW(cub, (IntPtr)0, out otra), "MsiOpenDatabase(cub)");
            // Las tablas en común (p. ej. _Validation) pueden chocar: eso queda en _MergeErrors y
            // no impide validar (lo mismo hace MsiVal2).
            MsiDatabaseMergeW(db, otra, "_MergeErrors");
            MsiCloseHandle(otra);
            // _MergeErrors no es parte del paquete: si queda, ICE03 la marca.
            IntPtr vista;
            if (MsiDatabaseOpenViewW(db, "DROP TABLE `_MergeErrors`", out vista) == 0) {
                MsiViewExecute(vista, IntPtr.Zero);
                MsiCloseHandle(vista);
            }
            Ok(MsiDatabaseCommit(db), "MsiDatabaseCommit");
        } finally {
            MsiCloseHandle(db);
        }
        MsiSetInternalUI(2, IntPtr.Zero); // INSTALLUILEVEL_NONE
        guardado = Recibir;
        // INSTALLLOGMODE_USER = 1 << 3.
        MsiSetExternalUIW(guardado, 1 << 3, IntPtr.Zero);
        try {
            // Sin IGNOREMACHINESTATE: en ese modo restringido no corren las DLL de las ICE. Abrir
            // el paquete no instala nada; solo se corre _ICESequence.
            Ok(MsiOpenPackageExW(copia, 0, out paquete), "MsiOpenPackageEx");
            try {
                Ok(MsiSequenceW(paquete, "_ICESequence", 0), "MsiSequence(_ICESequence)");
            } finally {
                MsiCloseHandle(paquete);
            }
        } finally {
            MsiSetExternalUIW(null, 0, IntPtr.Zero);
        }
        return mensajes.ToArray();
    }
}
'@
}

function Find-Cub {
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $val = Get-ChildItem $kits -Recurse -Filter 'MsiVal2-x86_en-us.msi' -ErrorAction SilentlyContinue |
        Sort-Object FullName -Descending | Select-Object -First 1
    if (-not $val) { return $null }
    $dir = Join-Path ([IO.Path]::GetTempPath()) 'axolot-msival2'
    $cub = Get-ChildItem $dir -Recurse -Filter darice.cub -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $cub) {
        $p = Start-Process msiexec -ArgumentList '/a', "`"$($val.FullName)`"", '/qn', "TARGETDIR=`"$dir`"" -Wait -PassThru
        if ($p.ExitCode -ne 0) { return $null }
        $cub = Get-ChildItem $dir -Recurse -Filter darice.cub -ErrorAction SilentlyContinue | Select-Object -First 1
    }
    return $cub.FullName
}

if (-not $Cub) { $Cub = Find-Cub }
if (-not $Cub -or -not (Test-Path $Cub)) {
    Write-Host 'validar-msi: darice.cub not found (install the Windows SDK MSI tools)'
    exit 2
}
$copia = Join-Path ([IO.Path]::GetTempPath()) ("axolot-ice-{0}.msi" -f [guid]::NewGuid())
Copy-Item -LiteralPath $Msi $copia
try {
    $mensajes = [AxolotIce]::Validar($copia, (Resolve-Path $Cub).Path)
} catch {
    Write-Host "validar-msi: $($_.Exception.Message)"
    exit 2
} finally {
    Remove-Item -LiteralPath $copia -Force -ErrorAction SilentlyContinue
}

# Cada mensaje: ICE<tab>tipo<tab>descripción[<tab>ayuda<tab>tabla<tab>columna<tab>claves…].
# Tipo: 0 = la ICE falló, 1 = error, 2 = aviso, 3 = información.
$errores = 0
$avisos = 0
foreach ($m in $mensajes) {
    $c = $m -split "`t"
    if ($c.Count -lt 3) { continue }
    $ice, $tipo, $texto = $c[0], $c[1], $c[2]
    $fila = if ($c.Count -gt 4) { "$ice/$($c[-1])" } else { $ice }
    $donde = if ($c.Count -gt 4) { ' [' + (($c[4..($c.Count - 1)] | Where-Object { $_ }) -join ' / ') + ']' } else { '' }
    switch ($tipo) {
        '0' { $errores++; Write-Host "FAILED  $ice $texto$donde" }
        '1' {
            if ($ice -in $Ignorar -or $fila -in $Ignorar) { $avisos++; Write-Host "ignored $ice $texto$donde" }
            else { $errores++; Write-Host "ERROR   $ice $texto$donde" }
        }
        '2' { $avisos++; Write-Host "warning $ice $texto$donde" }
    }
}
$ices = ($mensajes | ForEach-Object { ($_ -split "`t")[0] } | Sort-Object -Unique).Count
Write-Host ("validar-msi: {0} ICE ran, {1} errors, {2} warnings" -f $ices, $errores, $avisos)
if ($ices -lt 20) {
    Write-Host 'validar-msi: too few ICE ran; the validation did not work'
    exit 2
}
exit $(if ($errores) { 1 } else { 0 })
