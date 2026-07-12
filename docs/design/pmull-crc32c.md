# PMULL CRC32C Design and Status

## Context

PMULL is the AArch64 polynomial multiply instruction. It performs carry-less
multiplication: each input bit is a polynomial coefficient over GF(2), multiply
uses AND, and addition uses XOR. There are no integer carries.

CRC32C is also polynomial arithmetic over GF(2). A message is interpreted as a
polynomial, divided by the CRC32C generator polynomial, and the published CRC is
derived from the remainder. The current implementation uses the standard
reflected CRC32C polynomial:

```text
0x82f63b78
```

That makes PMULL a natural candidate for future acceleration, but only after the
polynomial model, reflection conventions, reduction constants, and output
equivalence are proven against the scalar reference.

## Completed Milestones

### PMULL Probe

The core crate builds an AArch64 PMULL probe when the target and compiler support
the required intrinsics. The probe exposes a 64x64 carry-less multiply and tests
it against a scalar Rust reference across fixed and deterministic values.

This proves that the binary can compile and execute a real PMULL instruction on
supported Raspberry Pi hardware.

### Backend Override Plumbing

The runtime backend enum includes an experimental `Aarch64Pmull` value, selected
only by:

```sh
RPICHECKSUM_BACKEND=aarch64-pmull
```

Automatic backend selection still chooses `Aarch64Crc` when available. For
large inputs, the explicit PMULL backend computes four chunk CRCs through the
existing CRC/scalar path and combines them with the verified PMULL polynomial
candidate.

### CRC32C Combine Reference

The core crate exposes:

```rust
pub fn crc32c_combine(crc_a: u32, crc_b: u32, len_b: u64) -> u32
```

It satisfies:

```rust
crc32c_combine(crc32c(A), crc32c(B), B.len() as u64) == crc32c(A || B)
```

The current implementation is pure safe Rust. It advances raw CRC state by zero
bytes using GF(2) matrix exponentiation and validates the result against the
scalar CRC implementation.

## Completed PMULL Math and Backend Work

### PMULL Multiply/Reduce Candidate

The core includes independent scalar carry-less multiplication and reflected
CRC32C reduction references. PMULL-backed multiplication is verified against
them across fixed and deterministic values.

### PMULL-Backed Combine Candidate

The PMULL-backed combine candidate uses the same public combine formula and is
verified against matrix advancement, concatenated input, and seeded CRC
behavior.

### CRC+PMULL Chunked Backend

The explicit backend splits large inputs into four chunks, computes each chunk
with the existing CRC/scalar path, and combines them with PMULL. The CLI and
benchmark matrix compare it directly with `scalar` and `aarch64-crc`.

## Pure PMULL Folding Implementation

Milestones F1-F5 are implemented and validated on Raspberry Pi 5. The original
chunked backend remains a baseline, while pure folding and CRC+PMULL fusion are
separate candidates. CRC instructions reduce the final 128-bit accumulator and
handle tails, so both candidates require PMULL and CRC at runtime.

### F1: Reference 128-Bit Representation

The safe, test-only two-lane representation proves physical lane order, raw
seed placement, little-endian block mapping, and all 128 one-bit basis blocks.
It also covers zero, deterministic, and seeded blocks.

### F2: Generated Folding Constants

Constants are generated from the full polynomial `0x11edc6f41` using
independent carry-less multiplication, polynomial division, reduction, bit
reversal, and `x^d mod G`. Revisit and collapse constants for one, two, four,
six, eight, and nine accumulators pass both natural-polynomial division and the
scalar CRC transition model. No unexplained constants are used by the C code.

### F3: One-Accumulator Folding Candidate

The private AArch64 C reference is compiled with
`-march=armv8-a+crypto+crc`. It folds 16-byte blocks with PMULL and PMULL2,
reduces the final accumulator with CRC instructions, and handles tails with
unaligned-safe loads. Its serial PMULL chain is correct but not competitive.

### F4: Multi-Accumulator Folding and Fusion

Independent four-, six-, eight-, and nine-accumulator candidates use generated
revisit-distance and collapse-tree constants. Nine accumulators are the
strongest tested pure-fold shape. A separate hybrid CRC+PMULL fusion candidate
is the strongest measured shape for medium-sized buffers.

### F5: Correctness and Performance Gates

Every candidate matches scalar and AArch64 CRC across lengths 0-4096,
boundaries, offsets 0-63, multiple seeds, deterministic and pseudo-random
inputs, and incremental splits. The pinned performance gate warms up, records
hardware state, calibrates 300 ms rounds, reports five-round statistics, and
covers 256 B through 32 MiB.

### F6: Explicit Backend Decision

F1-F5 passed, so two explicit modes are available:

- `RPICHECKSUM_BACKEND=aarch64-pmull-fold` runs the verified nine-accumulator
  pure-folding candidate for all input sizes.
- `RPICHECKSUM_BACKEND=aarch64-pmull-fusion` runs fusion for the inclusive
  16 KiB-4 MiB interval and uses AArch64 CRC outside it.

Both modes require their compiled candidate plus separate runtime PMULL and CRC
capabilities. `auto` remains `Aarch64Crc`: pure folding did not show a stable
win, and fusion has only a bounded size advantage.

## Safety Rule

Folding constants are generated and independently verified, not copied as
unexplained hexadecimal values. No PMULL checksum code is selected by `auto`
until it is proven correct and benchmarked on target Raspberry Pi hardware.

## Capability References

- [Arm ACLE feature macros](https://arm-software.github.io/acle/main/acle.html)
- [Arm Neon PMULL intrinsics](https://arm-software.github.io/acle/neon_intrinsics/advsimd.html)
- [Linux arm64 hardware capabilities](https://docs.kernel.org/arch/arm64/elf_hwcaps.html)
- [Rust AArch64 runtime feature detection](https://doc.rust-lang.org/std/arch/macro.is_aarch64_feature_detected.html)

Linux and Rust expose PMULL and CRC as separate runtime features. The folding
and fusion gates therefore test both; one capability is never inferred from the
other.

## Validation Commands

```sh
cargo fmt --check
cargo test
RPICHECKSUM_BACKEND=aarch64-pmull cargo test
RPICHECKSUM_BACKEND=aarch64-pmull-fold cargo test
RPICHECKSUM_BACKEND=aarch64-pmull-fusion cargo test
cargo build --release -p rpichecksum-cli
objdump -d target/release/rpichecksum | grep -iE 'crc32c|pmull'
printf 123456789 | target/release/rpichecksum crc32c -
printf 123456789 | RPICHECKSUM_BACKEND=aarch64-pmull target/release/rpichecksum crc32c -
printf 123456789 | RPICHECKSUM_BACKEND=aarch64-pmull-fold target/release/rpichecksum crc32c -
printf 123456789 | RPICHECKSUM_BACKEND=aarch64-pmull-fusion target/release/rpichecksum crc32c -
```

The expected checksum for `123456789` is:

```text
e3069283  -
```
