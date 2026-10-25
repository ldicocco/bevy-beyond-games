#!/bin/sh
# Runs inside the ch16-vm container: builds a small initramfs (busybox, the
# gpio-sim and CAN modules, the C library, /payload), boots the kernel under
# QEMU, runs /payload/test.sh in the VM, and powers off.
set -e
K=$(ls /kroot/lib/modules)
R=/tmp/rootfs
mkdir -p $R/bin $R/proc $R/sys $R/dev $R/tmp $R/mods $R/lib/aarch64-linux-gnu $R/payload
cp /bin/busybox $R/bin/busybox
for a in sh mount insmod ip sleep cat echo ls mkdir poweroff kill uname; do
  ln -sf busybox $R/bin/$a
done
for m in drivers/gpio/gpio-sim net/can/can net/can/can-raw drivers/net/can/dev/can-dev \
         drivers/net/can/vcan; do
  zstd -q -d /kroot/lib/modules/$K/kernel/$m.ko.zst -o $R/mods/$(basename $m).ko
done
# The programs are dynamically linked against glibc.
cp -L /lib/ld-linux-aarch64.so.1 $R/lib/
for l in libc.so.6 libm.so.6 libgcc_s.so.1; do
  cp -L /lib/aarch64-linux-gnu/$l $R/lib/aarch64-linux-gnu/
done
cp -r /payload/. $R/payload/
cat > $R/init <<'INIT'
#!/bin/sh
mount -t proc proc /proc; mount -t sysfs sys /sys; mount -t devtmpfs dev /dev
mount -t configfs none /sys/kernel/config
mount -t tmpfs tmp /tmp
for m in gpio-sim can can-raw can-dev vcan; do insmod /mods/$m.ko; done
ip link set lo up
echo "vm: $(uname -sr)"
cd /payload && sh ./test.sh
poweroff -f
INIT
chmod +x $R/init
(cd $R && find . | cpio -o -H newc 2>/dev/null | gzip -1) > /tmp/init.cpio.gz
exec qemu-system-aarch64 -M virt -cpu max -smp 2 -m 1024 -nographic -no-reboot \
  -nic none -kernel /kroot/boot/vmlinuz-$K -initrd /tmp/init.cpio.gz \
  -append "console=ttyAMA0 rdinit=/init quiet panic=-1"
