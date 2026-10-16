# A Linux VM in a container, for the chapter's GPIO and CAN programs on a
# machine without a Raspberry Pi: QEMU boots Ubuntu's generic arm64 kernel,
# which has gpio-sim and vcan as modules (the kernel of Docker Desktop's
# own VM has neither). For arm64 hosts, such as an Apple Silicon Mac; on an
# x86-64 Linux machine, load the modules on the machine itself instead.
#
#   docker build -t ch16-vm crates/ch16-raspberry-pi/vm
#   docker run --rm -v "$PWD/payload:/payload" ch16-vm
#
# `payload/` holds the programs (built for aarch64-unknown-linux-gnu) and a
# `test.sh`, which runs inside the VM; see `gpio-test.sh` and `can-test.sh`.
FROM ubuntu:24.04
RUN apt-get update -qq \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
      qemu-system-arm busybox-static cpio kmod zstd >/dev/null \
 && cd /tmp \
 && K=$(apt-cache depends linux-image-generic | awk '/Depends: linux-image-/ {print $2}' | sed 's/linux-image-//') \
 && apt-get download -qq linux-image-$K linux-modules-$K linux-modules-extra-$K \
 && for d in *.deb; do dpkg-deb -x $d /kroot; done \
 && depmod -b /kroot $K && rm -f *.deb && rm -rf /var/lib/apt/lists/*
COPY run-vm.sh /run-vm.sh
CMD ["/run-vm.sh"]
