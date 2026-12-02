# Creates a Linux test VM in VirtualBox from a cloud image (cloud-init).
#
#   pwsh scripts\linux-vm\crear-vm.ps1 -Distro debian13 -Imagen C:\VMs\axolot-linux-imagenes\disk.raw
#   pwsh scripts\linux-vm\crear-vm.ps1 -Distro nixos -Iso C:\VMs\axolot-linux-imagenes\nixos.iso
#
# With -Iso (distros with no cloud image: NixOS, Linux Mint) the disk starts empty and the VM
# boots from the ISO; anything to type is sent with `VBoxManage controlvm <vm> keyboardputstring`
# and checked with `screenshotpng` (see docs/LINUX-TESTING.md). Headless, like the others.
# A live session (Mint) ejects the ISO on shutdown: to use it again, attach it again
# (`VBoxManage storageattach <vm> --storagectl SATA --port 1 --device 0 --type dvddrive
# --medium <iso>`) and boot from the DVD first (`modifyvm <vm> --boot1 dvd --boot2 disk`).
#
# Rules on this PC:
# - VMs go in C:\VMs\axolot-linux-<distro>, never on P: (WinBtrfs locks up with VDIs).
# - NAT network only, with a port forward from 127.0.0.1 to the guest's SSH.
#   The guest reaches the PC's 127.0.0.1 through 10.0.2.2 (to serve it instalar.sh in tests).
# - Only one VM running at a time: the PC runs out of memory with two.
# - VirtualBox runs on WHP: 4 vCPUs, BIOS (EFI sometimes hangs on reboot), no USB, and
#   snapshots always with the VM powered off.
# - The image is converted to a dynamic VDI with a cap (-DiscoMB): it cannot grow beyond that.
param(
    [Parameter(Mandatory)] [string] $Distro,
    # Cloud image already verified: .raw, .vmdk, .vhd or .vdi.
    [string] $Imagen,
    # Instead of -Imagen: an install or live ISO (the disk is created empty).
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

# SSH key only for the test VMs (no passphrase; the guest is only reachable from 127.0.0.1).
$clave = Join-Path $Raiz 'axolot-linux-clave\id_ed25519'
if (-not (Test-Path $clave)) {
    New-Item -ItemType Directory -Force (Split-Path $clave) | Out-Null
    & ssh-keygen -q -t ed25519 -N '' -C 'axolot-linux-vm' -f $clave
    if ($LASTEXITCODE -ne 0) { throw 'ssh-keygen falló' }
}
$publica = (Get-Content "$clave.pub" -Raw).Trim()

# cloud-init NoCloud seed: a .viso (VirtualBox builds the ISO on the fly, no extra tools).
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
# The .viso is read with sh rules: paths use forward slashes.
$semillaSh = $semilla.Replace('\', '/')
$visoTxt = "--iprt-iso-maker-file-marker-bourne-sh 7c6a4a3e-2f0b-4e0e-9a55-a0c1d0a0f001`n--volume-id=cidata`n/user-data=$semillaSh/user-data`n/meta-data=$semillaSh/meta-data`n"
[IO.File]::WriteAllText($viso, $visoTxt, $utf8)

# Disk: a copy of the image as a dynamic VDI with a cap.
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
# With an ISO: the disk first (empty the first time, so the ISO boots; once installed, the disk).
if ($Iso) { & $vbm modifyvm $nombre --boot1 disk --boot2 dvd --boot3 none --boot4 none }
& $vbm storageattach $nombre --storagectl SATA --port 1 --device 0 --type dvddrive --medium $(if ($Iso) { $Iso } else { $viso })
if ($LASTEXITCODE -ne 0) { throw 'storageattach falló' }

Write-Host "VM $nombre creada. Encender: & '$vbm' startvm $nombre --type headless"
Write-Host "SSH: ssh -i $clave -p $Puerto -o StrictHostKeyChecking=no -o UserKnownHostsFile=NUL $Usuario@127.0.0.1"
