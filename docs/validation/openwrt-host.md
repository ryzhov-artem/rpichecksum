# OpenWrt host validation

Date: 2026-11-06

This records development-host validation only. No OpenWrt device, production
device, fleet endpoint, or OpenWrt SDK was accessed or modified during these
host checks. A later operator-run initial device smoke test is recorded in
[`openwrt-device.md`](openwrt-device.md).

## Source

```text
branch: feature/openwrt-support
base commit: 601e9f0d3ad33247e960c2d6afc4560de1df8841
source state: dirty development worktree (intentionally uncommitted)
```

Artifacts from this state are labelled `<commit>-dirty`; they are not
advertised as committed releases.

## Development host and toolchains

```text
Debian GNU/Linux 13.6 (trixie)
Linux 6.18.34+rpt-rpi-2712
AArch64, Raspberry Pi 5 Cortex-A76
rustc 1.97.1 (8bab26f4f 2026-07-14)
cargo 1.97.1 (c980f4866 2026-06-30)
Rust target: aarch64-unknown-linux-musl
GCC 14.2.0 (Debian 14.2.0-19)
musl/musl-dev/musl-tools 1.2.5-3.1~deb13u1 arm64
binutils 2.44
file 5.46
```

The Debian musl packages were extracted to a user-owned local toolchain because
system installation required an interactive sudo password. The system's Rust
default and `/usr/bin/rpichecksum` were not changed.

## Successful checks

Native formatting, unit tests and lint:

```sh
cargo fmt --all -- --check
cargo test --locked --offline --all-targets
cargo clippy --locked --offline --all-targets -- -D warnings
```

The suite passed 22 tests: 13 core tests and 9 CLI tests. Coverage includes an
independent Rust CRC32C reference, empty and known-vector inputs, every split of
an incremental update, lengths through 4096, unaligned/tail inputs, explicit
hardware/scalar agreement, unavailable-hardware selection, 1 MiB read-buffer
boundaries, manifest behavior, and read failures.

The same tests passed as AArch64 musl executables on the native AArch64 host:

```sh
CC_aarch64_unknown_linux_musl=/path/to/musl-gcc \
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=/path/to/musl-gcc \
RPICHECKSUM_REQUIRE_AARCH64_CRC=1 \
RUSTFLAGS='-C target-feature=+crt-static' \
cargo +stable test --locked --offline \
  --target aarch64-unknown-linux-musl --all-targets
```

The dirty development build succeeded with:

```sh
scripts/build-openwrt.sh \
  --working-tree \
  --musl-cc /path/to/musl-gcc
```

The committed-ref mode was separately exercised against exact base commit
`601e9f0d3ad33247e960c2d6afc4560de1df8841` using temporary output and target
directories. It built the requested clean source and removed its temporary
linked worktree. The two persistent worktrees were unchanged.

Release-level behavior passed:

```sh
scripts/test-release-cli.sh /absolute/path/to/static/rpichecksum
```

This covered file and stdin operation, empty input, `123456789`, scalar and
hardware modes, unsupported PMULL requests, read-buffer boundaries, multiple
buffers, manifest success, additional-file semantics, changed/missing entries,
and unreadable/missing input.

## Artifact inspection

The development artifact was 726,696 bytes. Its inspected properties were:

```text
ELF class: ELF64
machine: AArch64
endianness: little
interpreter: none
shared libraries: none
glibc symbol versions: none
CRC32C instructions: crc32cb crc32ch crc32cw crc32cx
PMULL instructions: none
```

The checksum recorded for the validated binary content was:

```text
caf38e598c8f73d0006693dd0329223dec1046c92254c3a830fc0393c5cd45d4
```

The final artifact directory also records its exact dirty source-state hash.
Two builds using separate Cargo target and artifact directories produced this
same binary size and SHA-256. This demonstrates byte-for-byte repeatability for
the recorded development source and pinned local toolchains; it is not a claim
about other hosts or unpinned inputs.

## Runtime backend and correctness

On the development Raspberry Pi:

```text
crc32c_backend: Aarch64Crc
backend_override: auto
aarch64_crc_compiled: yes
aarch64_crc: yes
aarch64_crc_runtime: yes
```

Both scalar and hardware modes returned `e3069283` for `123456789`. The release
test matrix produced identical scalar/hardware results at sizes around every C
tail width and the 1 MiB streaming boundary.

The development host advertises PMULL. The test device lacks PMULL, and the
artifact uses only the CRC32C instructions.

## Development-host resource measurements

These measurements were taken on the development Raspberry Pi.

```text
1 MiB x 1024 auto benchmark:
  elapsed_ms: 61.357
  throughput_mib_s: 16689.078

1 MiB x 1024 scalar benchmark:
  elapsed_ms: 11223.155
  throughput_mib_s: 91.240

32 MiB streaming file:
  maximum resident set size: 1040 KiB

manifest create, 256 small files:
  maximum resident set size: 1056 KiB

manifest verify, 256 small files:
  maximum resident set size: 1056 KiB
```

BusyBox `time -v` reported wall times below its 0.01-second display resolution
for the file and small-manifest cases. The benchmark's internal timer provides
the elapsed values above.

## Unperformed gates and blockers

- Initial execution, automatic ACLE backend selection, and the known CRC32C
  vector passed on the operator's OpenWrt test device.
- Codex did not access or modify the device; the device result was supplied by
  the operator and is recorded separately.
- Hardware/software agreement, multi-buffer file checks, and manifest tests
  have not yet run on the device.
- The smoke test validates the exercised paths on that device; it does not by
  itself validate every path against Linux 5.10.111 or the wider fleet.
- A matching OpenWrt `bcm27xx/bcm2711` SDK was unavailable for these checks.
- Therefore no `aarch64_cortex-a72` `.ipk` has been built or validated.
- No emulation test was used or claimed.
- No production installation, push, tag, publication, release, or deployment
  was performed.
