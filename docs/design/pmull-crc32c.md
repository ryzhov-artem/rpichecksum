# PMULL CRC32C Experiment Roadmap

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

Automatic backend selection still chooses `Aarch64Crc` when available. The PMULL
override currently validates PMULL availability and delegates checksum
calculation to the existing CRC/scalar path.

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

## Next Milestones

### PMULL Multiply/Reduce Candidate

Implement and test PMULL-backed polynomial multiply and reduction helpers for the
reflected CRC32C model. These helpers should remain isolated until their outputs
match trusted scalar references across broad test coverage.

### PMULL-Backed Combine Candidate

Replace the inner multiplication/reduction step in the combine path with a
PMULL-backed implementation, while keeping the public `crc32c_combine` behavior
bit-for-bit identical to the safe reference.

### CRC+PMULL Multi-Lane Backend

Build an experimental backend that splits large inputs into independent chunks,
uses AArch64 CRC instructions per chunk, and combines the chunk CRCs with the
PMULL-backed combine candidate. This should be benchmarked against the existing
single-chain CRC backend before any automatic selection is considered.

### Pure PMULL Folding Research

Research a pure PMULL folding backend that processes larger blocks with
precomputed constants and reduces the accumulator to the final CRC32C value.
Constants must be generated or verified against the reflected transition model;
they should not be copied blindly from unrelated CRC implementations.

## Safety Rule

No PMULL checksum code should be selected by `auto` until it is proven correct
against the scalar reference and benchmarked on target Raspberry Pi hardware.
Until then, PMULL paths must remain explicit, experimental, and easy to compare
against `scalar` and `aarch64-crc`.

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
