# Crea una VM de pruebas de Linux en VirtualBox a partir de una imagen cloud (cloud-init).
#
#   pwsh scripts\linux-vm\crear-vm.ps1 -Distro debian13 -Imagen C:\VMs\axolot-linux-imagenes\disk.raw
#   pwsh scripts\linux-vm\crear-vm.ps1 -Distro nixos -Iso C:\VMs\axolot-linux-imagenes\nixos.iso
#
# Con -Iso (distros sin imagen cloud: NixOS, Linux Mint) el disco queda vacío y la VM arranca del
# ISO; lo que haya que teclear se manda con `VBoxManage controlvm <vm> keyboardputstring` y se
# mira con `screenshotpng` (ver docs/PRUEBAS-LINUX.md). Sin ventana, igual que las demás.
# Una sesión en vivo (Mint) expulsa el ISO al apagar: para volver a usarla hay que ponerlo otra
# vez (`VBoxManage storageattach <vm> --storagectl SATA --port 1 --device 0 --type dvddrive
# --medium <iso>`) y arrancar primero del DVD (`modifyvm <vm> --boot1 dvd --boot2 disk`).
#
# Reglas de esta PC:
# - Las VMs van en C:\VMs\axolot-linux-<distro>, nunca en P: (WinBtrfs se bloquea con los VDI).
# - Solo red NAT, con un reenvío de puerto de 127.0.0.1 al SSH del invitado.
#   El invitado llega al 127.0.0.1 de la PC por 10.0.2.2 (para servirle instalar.sh en las pruebas).
# - Una sola VM encendida a la vez: la PC se queda sin memoria con dos.
# - VirtualBox corre sobre WHP: 4 vCPU, BIOS (el EFI a veces se traba al reiniciar), sin USB y
#   snapshots siempre con la VM apagada.
# - La imagen se convierte a un VDI dinámico con tope (-DiscoMB): no puede crecer más que eso.
param(
    [Parameter(Mandatory)] [string] $Distro,
    # Imagen cloud ya verificada: .raw, .vmdk, .vhd o .vdi.
    [string] $Imagen,
    # En vez de -Imagen: un ISO de instalación o en vivo (el disco se crea vacío).
    [string] $Iso,
    [int] $Puerto = 2222,
    [int] $DiscoMB = 30720,
    [int] $MemoriaMB = 6144,
    [int] $Cpus = 4,
    [string] $Usuario = 'axolot',
    [string] $Raiz = 'C:\VMs'
)
$ErrorActionPreference = 'Stop'
$vbm = 'C:\Program Files\Oracle\VirtualBox\VBoxManage.exe'
if ([bool]$Imagen -eq [bool]$Iso) { throw 'Hace falta -Imagen o -Iso (uno de los dos)' }
$nombre = "axolot-linux-$Distro"
$dir = Join-Path $Raiz $nombre
if (-not $dir.StartsWith('C:\VMs\', [StringComparison]::OrdinalIgnoreCase)) { throw "Las VMs solo van en C:\VMs: $dir" }
New-Item -ItemType Directory -Force $dir | Out-Null

# Clave SSH solo para las VMs de prueba (sin contraseña; el invitado solo se ve desde 127.0.0.1).
$clave = Join-Path $Raiz 'axolot-linux-clave\id_ed25519'
if (-not (Test-Path $clave)) {
    New-Item -ItemType Directory -Force (Split-Path $clave) | Out-Null
    & ssh-keygen -q -t ed25519 -N '' -C 'axolot-linux-vm' -f $clave
    if ($LASTEXITCODE -ne 0) { throw 'ssh-keygen falló' }
}
$publica = (Get-Content "$clave.pub" -Raw).Trim()

# Semilla NoCloud de cloud-init: un .viso (VirtualBox arma el ISO al vuelo, sin herramientas extra).
$semilla = Join-Path $dir 'semilla'
New-Item -ItemType Directory -Force $semilla | Out-Null
$utf8 = New-Object System.Text.UTF8Encoding $false
[IO.File]::WriteAllText("$semilla\meta-data", "instance-id: $nombre-1`nlocal-hostname: $nombre`n", $utf8)
$userData = @"
#cloud-config
users:
  - name: $Usuario
    shell: /bin/bash
    sudo: ALL=(ALL) NOPASSWD:ALL
    lock_passwd: true
    ssh_authorized_keys:
      - $publica
ssh_pwauth: false
growpart:
  mode: auto
  devices: ['/']
"@
[IO.File]::WriteAllText("$semilla\user-data", ($userData -replace "`r`n", "`n") + "`n", $utf8)
$viso = Join-Path $dir 'semilla.viso'
# El .viso se lee con reglas de sh: las rutas van con barras normales.
$semillaSh = $semilla.Replace('\', '/')
$visoTxt = "--iprt-iso-maker-file-marker-bourne-sh 7c6a4a3e-2f0b-4e0e-9a55-a0c1d0a0f001`n--volume-id=cidata`n/user-data=$semillaSh/user-data`n/meta-data=$semillaSh/meta-data`n"
[IO.File]::WriteAllText($viso, $visoTxt, $utf8)

# Disco: copia de la imagen a un VDI dinámico con tope.
$vdi = Join-Path $dir "$nombre.vdi"
if (Test-Path $vdi) { throw "Ya existe $vdi" }
if ($Iso) {
    & $vbm createmedium disk --filename $vdi --size $DiscoMB --format VDI --variant Standard
    if ($LASTEXITCODE -ne 0) { throw 'No se pudo crear el disco' }
} else {
    if ($Imagen -match '\.raw$|\.img$') {
        & $vbm convertfromraw $Imagen $vdi --format VDI
    } else {
        & $vbm clonemedium disk $Imagen $vdi --format VDI
    }
    if ($LASTEXITCODE -ne 0) { throw 'No se pudo convertir la imagen' }
    & $vbm modifymedium disk $vdi --resize $DiscoMB
    if ($LASTEXITCODE -ne 0) { throw 'No se pudo redimensionar el disco' }
}

& $vbm createvm --name $nombre --ostype Linux_64 --basefolder $Raiz --register
& $vbm modifyvm $nombre --cpus $Cpus --memory $MemoriaMB --vram 16 --firmware bios `
    --graphicscontroller vmsvga --audio-driver none --usb-ohci off --usb-ehci off --usb-xhci off `
    --mouse ps2 --keyboard ps2 --rtc-use-utc on `
    --nic1 nat --nic-type1 virtio --nat-pf1 "ssh,tcp,127.0.0.1,$Puerto,,22" `
    --nat-localhostreachable1 on `
    --uart1 0x3F8 4 --uart-mode1 file (Join-Path $dir 'serie.log')
if ($LASTEXITCODE -ne 0) { throw 'modifyvm falló' }
& $vbm storagectl $nombre --name SATA --add sata --controller IntelAhci --portcount 2
& $vbm storageattach $nombre --storagectl SATA --port 0 --device 0 --type hdd --medium $vdi --nonrotational on
# Con un ISO: primero el disco (vacío la primera vez, así arranca el ISO; ya instalado, el disco).
if ($Iso) { & $vbm modifyvm $nombre --boot1 disk --boot2 dvd --boot3 none --boot4 none }
& $vbm storageattach $nombre --storagectl SATA --port 1 --device 0 --type dvddrive --medium $(if ($Iso) { $Iso } else { $viso })
if ($LASTEXITCODE -ne 0) { throw 'storageattach falló' }

Write-Host "VM $nombre creada. Encender: & '$vbm' startvm $nombre --type headless"
Write-Host "SSH: ssh -i $clave -p $Puerto -o StrictHostKeyChecking=no -o UserKnownHostsFile=NUL $Usuario@127.0.0.1"
