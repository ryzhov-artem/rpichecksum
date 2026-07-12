# rpichecksum

`rpichecksum` is a Raspberry Pi optimized checksum and integrity CLI utility.

Version 0.1.3 focuses on CRC32C checksums, a safe Rust API, a small CLI, and
simple local `.deb` packaging for arm64.

## What CRC32C Is

CRC32C is the Castagnoli 32-bit cyclic redundancy check. It is useful for
detecting accidental data corruption such as storage, transfer, or memory
errors. It is not a cryptographic integrity mechanism and does not protect
against malicious tampering.

`rpichecksum` v0.1.3 does not implement a MAC. Keyed integrity with
HMAC-SHA256 or BLAKE3 keyed mode is planned for v0.2.

## Backend

The core Rust API accepts safe `&[u8]` inputs and dispatches at runtime:

- `Aarch64Crc` on AArch64 Linux when the C backend was compiled and the CPU
  reports the `crc` feature.
- `Aarch64Pmull` only when explicitly requested for the experimental
  CRC+PMULL chunked backend.
- `Aarch64PmullFold` only when explicitly requested for the nine-accumulator
  pure PMULL folding candidate.
- `Aarch64PmullFusion` only when explicitly requested for the CRC+PMULL fusion
  candidate; it uses fusion from 16 KiB through 4 MiB and CRC-only outside
  that measured interval.
- `Scalar` everywhere else.

On Raspberry Pi 5, the expected backend is `Aarch64Crc`. v0.1 uses the ARM CRC
instructions for checksum calculation. PMULL may be detected and reported by
`info`; for large inputs, the explicit PMULL backend computes four chunk CRCs
with the existing CRC/scalar path and combines them with PMULL polynomial
multiplication. Pure folding and fusion are separate explicit experiments.
Automatic selection remains conservative and never chooses a PMULL backend.

For comparison testing, the runtime backend can be overridden:

```sh
RPICHECKSUM_BACKEND=auto rpichecksum info
RPICHECKSUM_BACKEND=scalar rpichecksum crc32c README.md
RPICHECKSUM_BACKEND=aarch64-crc rpichecksum bench --size 1048576 --iterations 1024
RPICHECKSUM_BACKEND=aarch64-pmull rpichecksum info
RPICHECKSUM_BACKEND=aarch64-pmull-fold rpichecksum info
RPICHECKSUM_BACKEND=aarch64-pmull-fusion rpichecksum info
```

Supported values:

- `auto` selects the detected best backend.
- `scalar` forces the portable scalar implementation.
- `aarch64-crc` requests the AArch64 CRC backend and falls back to scalar if the
  CPU or binary does not support it.
- `aarch64-pmull` requests the experimental CRC+PMULL chunked backend and
  falls back to `aarch64-crc` or `scalar` if the CPU or binary does not
  support it.
- `aarch64-pmull-fold` requests the nine-accumulator pure PMULL folding
  candidate. It requires both PMULL and CRC because CRC instructions perform
  final reduction and tail handling.
- `aarch64-pmull-fusion` requests the measured fusion policy. It uses the
  fusion candidate for inclusive input sizes from 16 KiB through 4 MiB, and
  deliberately falls back to AArch64 CRC outside that interval.

Both new explicit modes fall back to `aarch64-crc` or `scalar` when their
compiled candidate or required CPU features are unavailable. Neither is used
by `auto`.

The PMULL design and implementation status is documented in
[`docs/design/pmull-crc32c.md`](docs/design/pmull-crc32c.md).

## CLI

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

Run a benchmark:

```sh
rpichecksum bench --size 1048576 --iterations 1024
```

Compare detected hardware dispatch against the scalar implementation on the
same machine:

```sh
rpichecksum bench --size 1048576 --iterations 1024 --compare
```

Compare all explicit CRC32C backends on the same machine:

```sh
rpichecksum bench --size 1048576 --iterations 1024 --compare-backends
```

Run the repeatable Raspberry Pi backend benchmark matrix:

```sh
scripts/bench-backends.sh
```

Run the pinned pure-folding and CRC+PMULL fusion candidate matrix:

```sh
scripts/bench-pmull-candidates.sh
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
reads that root and verifies every file path relative to it. v0.1 does not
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
reported as errors during manifest creation. This keeps the JSON Lines format
simple and portable while the package is still young.

Verification exits with:

- `0` when all entries are OK.
- `1` when any entry is failed or missing.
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
- `rpichecksum info` reports `crc32c_backend: Aarch64Crc`.
- The release binary contains CRC instructions such as `crc32cx`, `crc32cw`,
  `crc32ch`, and `crc32cb`.

## Debian Package

Build a local arm64 `.deb`:

```sh
packaging/deb/build-deb.sh
```

The package is written to:

```text
dist/rpichecksum_0.1.3_arm64.deb
```

Inspect it without installing:

```sh
dpkg-deb -I dist/rpichecksum_0.1.3_arm64.deb
dpkg-deb -c dist/rpichecksum_0.1.3_arm64.deb
packaging/deb/smoke-install.sh --extract-only dist/rpichecksum_0.1.3_arm64.deb
```

Install manually only when desired:

```sh
sudo apt install ./dist/rpichecksum_0.1.3_arm64.deb
```

For a real install/remove smoke test on a disposable target:

```sh
sudo packaging/deb/smoke-install.sh --system dist/rpichecksum_0.1.3_arm64.deb
```

## Roadmap

- v0.2 keyed integrity: HMAC-SHA256 or BLAKE3 keyed mode.
- v0.3 snapshot/manifest signing.
- v0.4 optional systemd timer for periodic directory verification.
- v0.5 PMULL-based experiments if there is a justified algorithmic use.
- v0.6 APT publication after package format stabilizes.
