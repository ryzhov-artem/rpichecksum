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

## Pure PMULL Folding Plan

The next experiment keeps the current chunked backend as a baseline and develops
a separate PMULL bulk-folding path. CRC instructions may reduce the final
128-bit accumulator and handle tails on CPUs that expose both features.

### F1: Reference 128-Bit Representation

Add a safe, test-only two-lane representation and prove physical lane order, raw
seed placement, little-endian block mapping, and all 128 one-bit basis blocks.
No runtime PMULL behavior changes in this step.

### F2: Generated Folding Constants

Generate constants from the full polynomial `0x11edc6f41` using independent
carry-less multiplication, polynomial division, reduction, bit reversal, and
`x^d mod G`. Cover one, two, four, six, eight, and nine accumulators, and
verify every value through natural polynomial division and the scalar CRC
transition model.

### F3: One-Accumulator Folding Candidate

Add a private AArch64 C candidate compiled with
`-march=armv8-a+crypto+crc`. Fold 16-byte blocks with PMULL and PMULL2, reduce
the final accumulator with CRC instructions, and handle tails with unaligned-safe
loads. This milestone is for correctness, not speed.

### F4: Multi-Accumulator Folding and Fusion

Add independent four-, six-, eight-, and nine-accumulator candidates with
generated revisit-distance and collapse-tree constants. Benchmark pure folding
separately from a hybrid CRC+PMULL fusion candidate.

### F5: Correctness and Performance Gates

Compare every candidate with scalar and AArch64 CRC results across exhaustive
short lengths, boundaries, offsets, seeds, deterministic and random inputs, and
incremental splits. Performance runs must warm up, pin a core, run long enough
for stable measurements, record hardware state, and cover 256 B through 32 MiB.

### F6: Explicit Backend Decision

Only after F1-F5 pass should
`RPICHECKSUM_BACKEND=aarch64-pmull-fold` be considered. It must require runtime
PMULL and CRC support if CRC instructions remain in the epilogue, and it must
not be selected by `auto` without a reproducible win over `Aarch64Crc` for a
documented size range.

## Safety Rule

Folding constants are generated and independently verified, not copied as
unexplained hexadecimal values. No PMULL checksum code is selected by `auto`
until it is proven correct and benchmarked on target Raspberry Pi hardware.

## Validation Commands

```sh
cargo fmt --check
cargo test
RPICHECKSUM_BACKEND=aarch64-pmull cargo test
cargo build --release -p rpichecksum-cli
objdump -d target/release/rpichecksum | grep -iE 'crc32c|pmull'
printf 123456789 | target/release/rpichecksum crc32c -
printf 123456789 | RPICHECKSUM_BACKEND=aarch64-pmull target/release/rpichecksum crc32c -
```

The expected checksum for `123456789` is:

```text
e3069283  -
```
