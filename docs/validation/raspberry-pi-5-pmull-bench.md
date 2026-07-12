# Raspberry Pi 5 PMULL Backend Benchmark Notes

## Machine

- Hardware: Raspberry Pi 5
- Architecture: AArch64
- Relevant CPU features: `crc32` and `pmull`

The PMULL backend work is experimental. Automatic backend selection still uses
`Aarch64Crc` when the AArch64 CRC instructions are available.

## Current PMULL Backend

`Aarch64Pmull` currently uses a CRC+PMULL chunked implementation:

- large buffers are split into four contiguous chunks
- each chunk is checksummed with the existing CRC/scalar path
- chunk CRCs are combined with the PMULL-backed combine candidate
- small buffers and unavailable PMULL fall back to the non-PMULL path

This is a correctness milestone, not the final performance design. The first
benchmark smoke showed that PMULL produced the same checksum as `Aarch64Crc`, but
did not yet produce a speed win. That is expected because this version still runs
CRC chunks sequentially and pays combine overhead.

Candidate coverage includes one-accumulator folding, 4/6/8/9 independent PMULL
accumulators, and a separate three-PMULL/four-CRC fusion shape. Fold9 and fusion
are now available only through explicit overrides; automatic selection remains
`Aarch64Crc`.

## Benchmark Matrix

Run the repeatable backend matrix from the repository root:

```sh
scripts/bench-backends.sh
```

The script builds the release binary and runs:

```sh
target/release/rpichecksum bench --compare-backends
```

for these sizes:

```text
1024
4096
16384
65536
262144
1048576
4194304
16777216
```

Each size uses a fixed iteration count chosen to keep total runtime practical
while still giving stable enough smoke numbers for comparing trends.

## Reading Results

The important fields are:

- `backend_name`
- `checksum`
- `throughput_mib_s`

For a valid run, all backend cases for the same size should report the same
checksum. This matrix is a useful routing smoke test; use the candidate gate
below for calibrated hardware-performance decisions.

## Folding Candidate Gate

Run the candidate matrix:

```sh
scripts/bench-pmull-candidates.sh
```

The script builds the release test binary, pins it to one CPU with `taskset`,
records CPU frequency and temperature, warms and calibrates every case to a
250–500 ms measurement target, and reports five-round minimum, median, and best
throughput. It covers 256 B through 32 MiB.

Baseline captured on Raspberry Pi 5, core 3, fixed at 2.4 GHz:

- target: 300 ms per round
- rounds: 5
- temperature: 47.95 C before, 57.30 C after
- all candidate checksums matched at every size

Selected median results in MiB/s:

| Size | AArch64 CRC | Chunked PMULL | Fold9x2 | Fusion v3s4x2 |
|---:|---:|---:|---:|---:|
| 4 KiB | 14,665 | 12,961 | 13,073 | 15,049 |
| 64 KiB | 17,008 | 3,940 | 14,947 | 26,459 |
| 1 MiB | 17,197 | 13,659 | 15,107 | 27,918 |
| 4 MiB | 16,691 | 15,582 | 14,675 | 21,852 |
| 16 MiB | 15,099 | 14,838 | 14,887 | 11,690 |
| 32 MiB | 14,193 | 14,077 | 14,186 | 10,581 |

## Interpretation

- One PMULL dependency chain is not competitive on this CPU.
- More independent pure-fold accumulators improve throughput; nine is the best
  tested pure-fold candidate, but it does not show a reproducible win over
  `Aarch64Crc`.
- The fusion candidate wins strongly from 4 KiB through 4 MiB and peaks near
  1 MiB, where its median is about 62% above CRC-only.
- Fusion loses its advantage at the larger memory-working-set sizes.
- Entering the current chunked-PMULL path at exactly 64 KiB is expensive and its
  threshold should not be reused for a future folding backend.

## Explicit Backend Policy

The validation gate supports these F6 decisions:

- `aarch64-pmull-fold` exposes Fold9 for direct experiments, but pure folding
  does not show a reproducible win over CRC-only.
- `aarch64-pmull-fusion` uses fusion for the inclusive 16 KiB-4 MiB interval.
  The 16 KiB lower bound avoids choosing a special path for very small buffers;
  the 4 MiB upper bound is the final measured point with a strong advantage.
- Outside the fusion interval, the explicit fusion mode uses AArch64 CRC.
- Both modes require separate PMULL and CRC runtime capabilities.
- `auto` remains `Aarch64Crc`.

Short post-routing smoke measurements reproduced the expected trend: matching
checksums for every explicit backend, fusion near 26.4 GiB/s at 64 KiB and
27.4 GiB/s at 1 MiB, and CRC fallback outside the policy interval. These short
runs validate routing only; the calibrated table above remains the performance
evidence.
