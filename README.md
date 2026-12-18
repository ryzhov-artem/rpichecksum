# rpichecksum

`rpichecksum` computes CRC32C checksums and verifies file manifests.

## Choose a package

| Goal | Install | What you get |
| --- | --- | --- |
| Run the CLI in a Node.js project | [`npm install @artemryzhov/rpichecksum`](https://www.npmjs.com/package/@artemryzhov/rpichecksum) | A prebuilt Linux CLI for ARM64 or x64, with no JavaScript API. |
| Build the CLI from source | [`cargo install --locked rpichecksum-cli`](https://crates.io/crates/rpichecksum-cli) | The same `rpichecksum` command. |
| Compute CRC32C in Rust | [`cargo add rpichecksum-core`](https://crates.io/crates/rpichecksum-core) | A library for whole buffers and incremental checksums. |

Both Cargo builds need a C compiler. For system-wide installation, see the
[signed Debian and Amazon Linux packages](https://apt.ryzhov.website/).

The npm package requires glibc 2.34+ and Node.js `^22.15.0 || >=24.0.0`.
Keep optional dependencies enabled so npm installs the matching binary
automatically. In CI, run the installed command and verify the checksum.

```sh
./node_modules/.bin/rpichecksum info
printf %s 123456789 | ./node_modules/.bin/rpichecksum crc32c - | grep '^e3069283 '
```

## What CRC32C Is

CRC32C is the Castagnoli 32-bit cyclic redundancy check. It is useful for
detecting accidental data corruption such as storage, transfer, or memory
errors. It is not a cryptographic integrity mechanism and does not protect
against malicious tampering.

`rpichecksum` v0.1.4 does not implement a MAC. Keyed integrity with
HMAC-SHA256 or BLAKE3 keyed mode is planned for v0.2.

## Backend

The core Rust API accepts safe `&[u8]` inputs and dispatches at runtime:

- `aarch64-crc` on AArch64 Linux when the C backend was compiled and the CPU
  reports the `crc` feature.
- `x86-sse42` on x86_64 when the C backend was compiled and the CPU reports
  SSE4.2.
- `scalar` everywhere else: a portable slicing-by-8 implementation.

On Raspberry Pi 5, the expected backend is `aarch64-crc`. v0.1 uses the ARM CRC
instructions. PMULL may be detected and reported by `info`, but PMULL is not
used in v0.1.

`info` separately reports whether the ACLE C backend was compiled, whether the
processor advertises `crc`, and whether the accelerated backend is usable. An
unsupported `RPICHECKSUM_BACKEND` value is rejected rather than silently
treated as `auto`.

For comparison testing, the runtime backend can be overridden:

```sh
RPICHECKSUM_BACKEND=auto rpichecksum info
RPICHECKSUM_BACKEND=scalar rpichecksum crc32c README.md
RPICHECKSUM_BACKEND=aarch64-crc rpichecksum bench --size 1048576 --iterations 1024
```

Supported values:

- `auto` selects the detected best backend.
- `scalar` forces the portable scalar implementation.
- `aarch64-crc` requests the AArch64 CRC backend and falls back to scalar if the
  CPU or binary does not support it.
- `x86-sse42` requests the x86_64 SSE4.2 backend, with the same fallback.

## CLI

Print the version with `rpichecksum --version`, or the usage summary with
`rpichecksum --help`.

Print runtime information:

```sh
rpichecksum info
```

Checksum one or more files:

```sh
rpichecksum crc32c README.md
rpichecksum crc32c file1.bin file2.bin
```

Checksum stdin:

```sh
cat file.bin | rpichecksum crc32c -
```

Create a manifest:

```sh
rpichecksum manifest create ./data --output data.rpichecksum.jsonl
```

Verify a manifest:

```sh
rpichecksum manifest verify data.rpichecksum.jsonl
```

Verify a tree that was moved or copied elsewhere, ignoring the recorded root:

```sh
rpichecksum manifest verify data.rpichecksum.jsonl --root /mnt/backup/data
```

Also report files added since the manifest was created, as `EXTRA` lines that
fail verification. A directory that cannot be read is reported as `FAILED` and
counted as `unreadable`, since it may hide extra files, and the walk continues:

```sh
rpichecksum manifest verify data.rpichecksum.jsonl --strict
```

Run a benchmark:

```sh
rpichecksum bench --size 1048576 --iterations 1024
```

Each benchmark times five runs by default (`--runs N` to change) and reports
the median throughput with the slowest and fastest run.

Compare detected hardware dispatch against the scalar implementation on the
same machine:

```sh
rpichecksum bench --size 1048576 --iterations 1024 --compare
```

## Manifest Format

Manifests are JSON Lines files. The first line is a header:

```json
{"format":"rpichecksum-manifest-v1","algorithm":"crc32c","root":"/absolute/root"}
```

Each following line records one regular file:

```json
{"path":"relative/path","size":123,"crc32c":"deadbeef"}
```

`manifest create` writes `root` as an absolute canonical path. `manifest verify`
reads that root and verifies every file path relative to it, unless
`--root DIR` names a different directory to verify against. v0.1 does not
follow symlinks. Symlinks are ignored during manifest creation, and a manifest
entry that resolves to a symlink during verification is reported as failed.

The manifest output file must be outside the scanned root. This prevents a
create operation from accidentally including an existing manifest from the same
directory tree. For example, use:

```sh
rpichecksum manifest create ./data --output ./data.rpichecksum.jsonl
```

instead of writing `./data/manifest.jsonl`.

Manifest paths must be valid UTF-8 in v0.1.x. Non-UTF-8 filesystem names are
reported as errors during manifest creation, and command-line arguments that
are not valid UTF-8 are rejected with exit status 2. This keeps the JSON Lines format
simple and portable while the package is still young.

Verification exits with:

- `0` when all entries are OK.
- `1` when any entry is failed or missing, any file is extra under `--strict`,
  or the manifest cannot be read.
- `2` for usage or manifest parse errors.

## Raspberry Pi Validation

On a Raspberry Pi 5 / AArch64 Linux target, run:

```sh
uname -a
dpkg --print-architecture
grep -m1 '^Features' /proc/cpuinfo || true
cargo test
cargo build --release -p rpichecksum-cli
target/release/rpichecksum info
target/release/rpichecksum crc32c README.md
printf '123456789' | target/release/rpichecksum crc32c -
target/release/rpichecksum bench --size 1048576 --iterations 1024
objdump -d target/release/rpichecksum | grep -Ei 'crc32|pmull' || true
```

Expected target facts:

- `uname -a` reports `aarch64`.
- `dpkg --print-architecture` reports `arm64`.
- `/proc/cpuinfo` features include `crc32`.
- `rpichecksum info` reports `crc32c_backend: aarch64-crc`.
- The release binary contains CRC instructions such as `crc32cx`, `crc32cw`,
  `crc32ch`, and `crc32cb`.

## Debian Package

Build a local arm64 `.deb`:

```sh
packaging/deb/build-deb.sh
```

The package is written to:

```text
dist/rpichecksum_0.1.4_arm64.deb
```

Inspect it without installing:

```sh
dpkg-deb -I dist/rpichecksum_0.1.4_arm64.deb
dpkg-deb -c dist/rpichecksum_0.1.4_arm64.deb
packaging/deb/smoke-install.sh --extract-only dist/rpichecksum_0.1.4_arm64.deb
```

Install manually only when desired:

```sh
sudo apt install ./dist/rpichecksum_0.1.4_arm64.deb
```

For a real install/remove smoke test on a disposable target:

```sh
sudo packaging/deb/smoke-install.sh --system dist/rpichecksum_0.1.4_arm64.deb
```

## AArch64 OpenWrt

This build profile was designed for an OpenWrt snapshot based on `r19750`,
with target `bcm27xx/bcm2711` and package architecture `aarch64_cortex-a72`.

The static `aarch64-unknown-linux-musl` executable uses hardware CRC32C
when the AArch64 `crc32` CPU feature is available and falls back to scalar
CRC32C otherwise. PMULL is not required.

Use [`scripts/build-openwrt.sh`](scripts/build-openwrt.sh) to build the executable
and [`scripts/inspect-openwrt-binary.sh`](scripts/inspect-openwrt-binary.sh) to
inspect it. SDK requirements and hardware-family settings are documented in
[`packaging/openwrt/README.md`](packaging/openwrt/README.md).

## Roadmap

- v0.2 keyed integrity: HMAC-SHA256 or BLAKE3 keyed mode.
- v0.3 snapshot/manifest signing.
- v0.4 optional systemd timer for periodic directory verification.
- v0.5 PMULL-based experiments if there is a justified algorithmic use.
