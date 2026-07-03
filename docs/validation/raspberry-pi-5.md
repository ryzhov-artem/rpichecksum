# Raspberry Pi 5 Validation

Date: 2026-07-03

Target:

```text
Linux raspberrypi 6.18.33+rpt-rpi-2712 #1 SMP PREEMPT Debian 1:6.18.33-1+rpt1 (2026-06-01) aarch64 GNU/Linux
dpkg architecture: arm64
CPU features: fp asimd evtstrm aes pmull sha1 sha2 crc32 atomics fphp asimdhp cpuid asimdrdm lrcpc dcpop asimddp
rustc 1.96.0 (ac68faa20 2026-05-25)
cargo 1.96.0 (30a34c682 2026-05-25)
gcc (Debian 14.2.0-19) 14.2.0
```

Checks:

```text
cargo fmt --check: passed
cargo test: passed, 9 tests
cargo build --release -p rpichecksum-cli: passed
```

Release CLI:

```text
rpichecksum 0.1.0
arch: aarch64
crc32c_backend: Aarch64Crc
aarch64_crc: yes
aarch64_pmull: yes
deb_arch: arm64
note: v0.1 uses CRC hardware, not PMULL

target/release/rpichecksum crc32c README.md
7b308545  README.md

printf '123456789' | target/release/rpichecksum crc32c -
e3069283  -
```

Benchmark:

```text
target/release/rpichecksum bench --size 1048576 --iterations 1024
backend: Aarch64Crc
size: 1048576
iterations: 1024
checksum: 631ea627
elapsed_ms: 60.487
throughput_mib_s: 16929.206
```

Disassembly:

```text
objdump found crc32cx, crc32cw, crc32ch, and crc32cb in rpichecksum_crc32c_aarch64.
PMULL was not required for v0.1.
```

Package:

```text
packaging/deb/build-deb.sh: passed
dpkg-deb -I dist/rpichecksum_0.1.0_arm64.deb: passed
dpkg-deb -c dist/rpichecksum_0.1.0_arm64.deb: passed
dpkg-deb -x dist/rpichecksum_0.1.0_arm64.deb /tmp/rpichecksum-deb-test: passed
/tmp/rpichecksum-deb-test/usr/bin/rpichecksum info: selected Aarch64Crc
/tmp/rpichecksum-deb-test/usr/bin/rpichecksum crc32c README.md: 7b308545
```
