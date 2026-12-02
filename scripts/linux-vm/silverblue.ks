# Instalación desatendida de Fedora Silverblue (Fedora Atomic) en una VM de prueba, en modo texto
# y sin tocar nada a mano. Se le pasa al instalador del ISO desde la consola de GRUB (tecla c),
# tecleado desde fuera con `VBoxManage controlvm <vm> keyboardputstring`:
#
#   linux /images/pxeboot/vmlinuz inst.stage2=hd:LABEL=Fedora-45-Silverblue-x86_64 inst.text inst.ks=http://10.0.2.2:8765/pruebas/silverblue.ks
#   initrd /images/pxeboot/initrd.img
#   boot
#
# CLAVE_PUBLICA se cambia por la clave de las VMs (id_ed25519.pub) al copiarlo a la carpeta
# que se sirve. Deja el usuario `axolot` con esa clave, sudo sin contraseña y SSH, y apaga.
text
# De dónde sale el sistema (la imagen de ostree que trae el propio ISO).
%include /usr/share/anaconda/interactive-defaults.ks
lang en_US.UTF-8
keyboard us
timezone UTC --utc
network --bootproto=dhcp --device=link --activate
zerombr
clearpart --all --initlabel
autopart
rootpw --lock
user --name=axolot --groups=wheel
sshkey --username=axolot "CLAVE_PUBLICA"
firstboot --disable
poweroff

%post
echo "axolot ALL=(ALL) NOPASSWD:ALL" >/etc/sudoers.d/axolot
chmod 440 /etc/sudoers.d/axolot
systemctl enable sshd
%end
