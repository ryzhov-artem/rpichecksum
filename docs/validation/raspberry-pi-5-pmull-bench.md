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

The next performance goal is interleaved CRC lanes: run several independent CRC
dependency chains over one buffer so the CPU has more work to schedule, then use
PMULL-backed combine to merge the lanes.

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
checksum. Performance should be treated as exploratory until the PMULL backend
uses interleaved CRC lanes or a proven pure PMULL folding path.
