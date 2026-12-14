# AArch64 OpenWrt support

## Scope and validation boundary

The initial validation profile uses the following hardware and software.

- Raspberry Pi Compute Module 4 Rev 1.1
- four Cortex-A72 cores (`CPU implementer 0x41`, `CPU part 0xd08`)
- AArch64 with the `crc32` feature
- OpenWrt snapshot based on r19750
- target `bcm27xx/bcm2711`
- package architecture `aarch64_cortex-a72`
- Linux 5.10.111 and musl 1.2.3
- BusyBox 1.35.0 and `opkg`

The standalone target is `aarch64-unknown-linux-musl`. Device validation is
limited to the BCM2711 profile above.

An operator-run initial smoke test passed on an OpenWrt device using
the recorded standalone artifact. It confirmed application startup, automatic
selection of the ACLE `Aarch64Crc` backend, runtime CRC support, and the
`123456789` CRC32C vector. See
[`validation/openwrt-device.md`](validation/openwrt-device.md).
Hardware/software agreement, multi-buffer file checks, and manifest workflows
remain pending on the device. Before wider deployment, complete those checks
and verify that each intended hardware/firmware population matches this
profile.

CRC32C detects accidental corruption. It is not a cryptographic hash,
signature, MAC, or authentication mechanism and does not protect against an
adversary who can change both data and checksum.

## CRC implementation and dispatch

The portable C backend implements the reflected Castagnoli polynomial. The
AArch64 C backend uses Arm C Language Extensions (ACLE) from `<arm_acle.h>`:

- `__crc32cb`
- `__crc32ch`
- `__crc32cw`
- `__crc32cd`

These are the CRC32C intrinsics. The similarly named `__crc32b/h/w/d`
intrinsics implement a different polynomial and are not used.

The accelerated C unit uses `-march=armv8-a+crc`. The OpenWrt build uses
`-march=armv8-a` for scalar C and the generic AArch64 CPU for Rust.
Rust dispatch selects hardware only when the C backend compiled
and `std::arch::is_aarch64_feature_detected!("crc")` succeeds at runtime.
Unaligned multi-byte input is copied with `memcpy`; byte, halfword, word and
doubleword tails are handled explicitly. PMULL is neither compiled nor needed.

The diagnostic command reports both compilation and runtime state:

```text
crc32c_backend: aarch64-crc
aarch64_crc_compiled: yes
aarch64_crc: yes
aarch64_crc_runtime: yes
```

`RPICHECKSUM_BACKEND=scalar` explicitly tests the fallback.
`RPICHECKSUM_BACKEND=aarch64-crc` requests the accelerated backend and reports
`scalar` if it is unavailable. Unknown backend names produce a CLI error.

## Pinned development-host prerequisites

The locally tested host versions are:

- Debian 13.6 (trixie), AArch64, Linux 6.18.34
- Rust and Cargo 1.97.1
- Rust target `aarch64-unknown-linux-musl`
- GCC 14.2.0
- Debian `musl`, `musl-dev`, and `musl-tools` 1.2.5-3.1~deb13u1
- GNU binutils 2.44 and file 5.46

The workspace selects an exact Rust release through `rust-toolchain.toml`.
The build script verifies both Rust and Cargo against that pin. From the
repository root, install the normal build prerequisites on Debian with:

```sh
sudo apt update
sudo apt install --no-install-recommends musl-tools binutils file
rustup toolchain install
rustup target add aarch64-unknown-linux-musl
cargo fetch --locked
```

Verify them:

```sh
rustc --version --verbose
cargo --version --verbose
rustup target list --installed
musl-gcc --version
musl-gcc -dumpmachine
readelf --version
objdump --version
file --version
```

For the recorded local validation, sudo required a password, so the same three
signed Debian musl packages were extracted under
`~/.local/opt/rpichecksum-musl/1.2.5-debian13` and their wrapper paths were
relocated. This is a development-host workaround, not a repository dependency.

## Building the standalone artifact

The build checks that the Cargo package version matches `PKG_VERSION` in the
OpenWrt recipe. Run `scripts/check-release-version.sh` to check the versions
directly after fetching the locked dependencies.

The source mode is mandatory. To include current uncommitted development work,
build the current worktree explicitly:

```sh
scripts/build-openwrt.sh \
  --working-tree \
  --musl-cc "$(command -v musl-gcc)"
```

A build from a checkout with uncommitted changes is marked `dirty` in the
artifact path and metadata. Use `--ref` for an exact committed revision.

```sh
scripts/build-openwrt.sh \
  --ref COMMIT_HASH \
  --musl-cc "$(command -v musl-gcc)"
```

`--ref` resolves a commit, creates a detached temporary linked worktree, checks
that it is clean and at the requested commit, and removes only that temporary
worktree. It does not assume `.git` is a directory. The build uses:

- `cargo build --locked --offline --release`
- target `aarch64-unknown-linux-musl`
- the same musl compiler as the Rust linker and `build.rs` C compiler
- `-C target-cpu=generic -C target-feature=+crt-static`
- release C flags supplied by the source, with inherited `CFLAGS` variants
  cleared
- no `target-cpu=native`, global CRC, PMULL or crypto feature
- `RPICHECKSUM_REQUIRE_AARCH64_CRC=1`, which makes a missing C backend fatal

Artifacts are placed under:

```text
dist/openwrt/aarch64-unknown-linux-musl/
  cm4-aarch64-crc/
    <commit>-<clean-or-dirty>/<timestamp>/
```

Each directory contains:

- `rpichecksum`
- `SHA256SUMS`
- `build-info.txt`
- `inspection.txt`
- `source-status.txt`
- `source-files.sha256`

The metadata records the source commit and state hash, target/profile,
toolchains, relevant flags, binary size and checksum. A timestamped output
directory prevents an unrelated artifact from being overwritten. Inputs are
pinned and recorded, but byte-for-byte reproducibility must be reported only
after comparing independent builds.

## Host inspection and tests

The build calls the fail-closed inspector automatically. It can also be run
directly:

```sh
scripts/inspect-openwrt-binary.sh /absolute/path/to/rpichecksum
```

It requires `file`, `readelf`, `objdump`, `sha256sum`, and `stat`. It verifies
a little-endian AArch64 ELF64 executable with an entry point and an executable
load segment, all intended CRC32C instructions, and the absence of an ELF
interpreter, `NEEDED` libraries, glibc/C++ symbol versions, and PMULL instructions.
Both fixed-address static executables and static PIE are supported.

Run library, CLI and release-level tests:

```sh
cargo fmt --all -- --check
cargo test --locked --offline --all-targets
cargo clippy --locked --offline --all-targets -- -D warnings
cargo build --locked --offline --release -p rpichecksum-cli
scripts/test-release-cli.sh /absolute/path/to/static/rpichecksum
```

The release script requires Bash, standard utilities including `truncate` and
`readlink -f`, and an AArch64 CPU with CRC32 support. It checks empty input,
the `123456789` vector, scalar/hardware agreement, C tail widths, 1 MiB
read-buffer boundaries, multiple buffers, stdin and file input, manifest
creation and verification, changed or missing files, and rejection of a PMULL
backend request. The unreadable-input assertion runs only under an
unprivileged account.

Host success and ELF inspection are not substitutes for execution on the
test device. The initial real-device startup, dispatch, and known-vector
smoke checks passed, but the unperformed device checks listed in the validation
report remain separate release gates.

## Resource and manifest behavior

File checksumming streams through a fixed 1 MiB buffer; it does not load the
whole file. The `bench` command intentionally allocates its requested test
buffer and is not an automatic filesystem scan.

Manifest creation recursively collects regular-file paths and then manifest
entries in memory. Manifest verification parses all entries before checking
them. Memory therefore grows with entry count and path length, but not with the
total byte size of the files being checksummed. This is acceptable for the
bounded pilot and should be measured against real intended directory sizes.

Manifest v1 semantics are:

- the header stores an absolute canonical root;
- entries store UTF-8 relative paths, file size and CRC32C;
- symlinks are skipped during creation and rejected if an entry becomes one;
- every recorded entry is checked for existence, regular-file type, size and
  CRC32C;
- default verification checks recorded entries, while `--strict` also reports
  additional files;
- mode, owner, group, timestamps, xattrs, ACLs, inode identity and directory
  metadata are not verified.

## OpenWrt package

Validate the standalone executable first. The genuine OpenWrt package recipe
is under `packaging/openwrt`; it consumes the inspected static binary and
installs only `/usr/bin/rpichecksum`. See `packaging/openwrt/README.md` for the
matching-SDK procedure.

Do not rename a `.deb` to `.ipk`. The expected package architecture is
`aarch64_cortex-a72`. If the matching SDK contains x86-64 host tools, it cannot
run natively on this AArch64 Raspberry Pi. Until a compatible matching SDK is
available and the recipe is actually built and inspected, the standalone
binary is validated but the `.ipk` is not.

## Manual device validation

Run these checks on a test device. They use BusyBox `sh` syntax and require no compiler,
Rust, `file`, `readelf`, `od`, `timeout`, or `cksum` on the device.

First inspect the device without changing it:

```sh
uname -a
uname -m
cat /etc/openwrt_release
grep -m1 '^model name' /proc/cpuinfo 2>/dev/null || true
grep -m1 '^CPU implementer' /proc/cpuinfo 2>/dev/null || true
grep -m1 '^CPU part' /proc/cpuinfo 2>/dev/null || true
grep -m1 '^Features' /proc/cpuinfo 2>/dev/null || true
opkg print-architecture
df -h /overlay /tmp 2>/dev/null || df -h
```

Copy the inspected standalone binary to
`/tmp/rpichecksum-pilot/rpichecksum` by the existing authorized transfer
method. `/tmp` is RAM-backed, so use only this small artifact and bounded test
fixtures. Then replace the checksum below with the value from `SHA256SUMS`:

```sh
set -eu
PILOT=/tmp/rpichecksum-pilot
BIN=$PILOT/rpichecksum
EXPECTED_SHA256='REPLACE_WITH_SHA256SUMS_VALUE'

test -f "$BIN"
printf '%s  %s\n' "$EXPECTED_SHA256" "$BIN" | sha256sum -c -
chmod 0755 "$BIN"

"$BIN" info
printf '123456789' | "$BIN" crc32c -
printf '123456789' | RPICHECKSUM_BACKEND=scalar "$BIN" crc32c -
printf '123456789' | RPICHECKSUM_BACKEND=aarch64-crc "$BIN" crc32c -

mkdir -p "$PILOT/data"
printf 'openwrt-pilot\n' > "$PILOT/data/small.txt"
"$BIN" crc32c "$PILOT/data/small.txt"
SCALAR_RESULT=$(RPICHECKSUM_BACKEND=scalar "$BIN" crc32c "$PILOT/data/small.txt")
HARDWARE_RESULT=$(RPICHECKSUM_BACKEND=aarch64-crc "$BIN" crc32c "$PILOT/data/small.txt")
test "$SCALAR_RESULT" = "$HARDWARE_RESULT"
printf '%s\n' "$SCALAR_RESULT"

"$BIN" manifest create "$PILOT/data" --output "$PILOT/manifest.jsonl"
"$BIN" manifest verify "$PILOT/manifest.jsonl"
time "$BIN" crc32c "$PILOT/data/small.txt"
```

Expected essentials are `arch: aarch64`, `aarch64_crc_compiled: yes`,
`aarch64_crc: yes`, `aarch64_crc_runtime: yes`, selected backend
`aarch64-crc`, vector `e3069283`, and identical scalar/hardware checksums.

This staged pilot does not replace `/usr/bin/rpichecksum`. Remove it with:

```sh
rm -rf /tmp/rpichecksum-pilot
```

Only after the standalone pilot passes should an `.ipk` pilot be considered.
Before any replacement, preserve and inventory the prior state on persistent
storage:

```sh
BACKUP=/root/rpichecksum-before-pilot
mkdir -p "$BACKUP"
opkg status rpichecksum > "$BACKUP/opkg-status.txt" 2>&1 || true
if test -f /usr/bin/rpichecksum; then
    cp -p /usr/bin/rpichecksum "$BACKUP/rpichecksum"
    sha256sum "$BACKUP/rpichecksum" > "$BACKUP/rpichecksum.sha256"
fi
```

Keep the previous `.ipk` as well; restoring only a copied binary does not fully
restore package-manager state. Package installation, removal and restoration
must be separately authorized after the exact `.ipk` and rollback artifact are
reviewed.

If temporary standalone placement in `/usr/bin` is later authorized, use the
backup above and an atomic rename rather than overwriting the running path:

```sh
cp "$BIN" /usr/bin/rpichecksum.pilot-new
chmod 0755 /usr/bin/rpichecksum.pilot-new
mv /usr/bin/rpichecksum.pilot-new /usr/bin/rpichecksum
/usr/bin/rpichecksum info
```

Restore the prior standalone binary with:

```sh
test -f "$BACKUP/rpichecksum"
cp "$BACKUP/rpichecksum" /usr/bin/rpichecksum.restore
chmod 0755 /usr/bin/rpichecksum.restore
mv /usr/bin/rpichecksum.restore /usr/bin/rpichecksum
sha256sum -c "$BACKUP/rpichecksum.sha256"
```

For a separately authorized package pilot, stage the matching inspected `.ipk`
and its checksum under `/tmp/rpichecksum-pilot`, then run:

```sh
IPK=/tmp/rpichecksum-pilot/rpichecksum_0.1.3-1_aarch64_cortex-a72.ipk
IPK_SHA256='REPLACE_WITH_REVIEWED_IPK_SHA256'
printf '%s  %s\n' "$IPK_SHA256" "$IPK" | sha256sum -c -
opkg install "$IPK"
/usr/bin/rpichecksum info
```

Rollback must use the previously retained package artifact when one existed:

```sh
opkg remove rpichecksum
# If there was a previous package, restore its exact saved .ipk:
# opkg install /root/rpichecksum-before-pilot/previous-rpichecksum.ipk
```

If the previous binary was not package-managed, restore it with the standalone
procedure above. Do not mix manual binary restoration with an `opkg` database
entry and claim that the original state was fully restored.
