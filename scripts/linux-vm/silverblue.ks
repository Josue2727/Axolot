# Unattended install of Fedora Silverblue (Fedora Atomic) in a test VM, in text mode and
# hands-off. It is passed to the ISO's installer from the GRUB console (key c), typed from
# outside with `VBoxManage controlvm <vm> keyboardputstring`:
#
#   linux /images/pxeboot/vmlinuz inst.stage2=hd:LABEL=Fedora-45-Silverblue-x86_64 inst.text inst.ks=http://10.0.2.2:8765/pruebas/silverblue.ks
#   initrd /images/pxeboot/initrd.img
#   boot
#
# CLAVE_PUBLICA is replaced by the VMs' key (id_ed25519.pub) when copying this file to the
# served folder. It leaves the user `axolot` with that key, passwordless sudo and SSH, and powers off.
text
# Where the system comes from (the ostree image the ISO itself carries).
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
