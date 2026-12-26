#!/bin/sh
# Run in the project's dotvoice-builder image with bin/offline mounted as /out.
set -eu
cd /out
cc() { python3 -m ziglang cc -target arm-linux-musleabi -mcpu=cortex_a7 -mfloat-abi=softfp -fPIC -ffreestanding -fno-stack-protector -O2 -c "$@"; }
# Link-time import declarations only. Use the actual Android libc on device.
printf '%s\n' 'void read(void){} void write(void){} void _exit(void){}' >/tmp/imports.c
cc /tmp/imports.c -o /tmp/imports.o
arm-linux-gnueabihf-ld -shared -soname libc.so /tmp/imports.o -o /tmp/libc.so
cc /src/listen.c -o /tmp/listen.o
arm-linux-gnueabihf-objcopy --remove-section=.ARM.exidx --remove-section=.ARM.extab /tmp/listen.o
arm-linux-gnueabihf-ld -pie --dynamic-linker /system/bin/linker --hash-style=both --allow-shlib-undefined -z noexecstack -z relro -z now /tmp/listen.o -L. -lvosk -L/tmp -lc -o listen
