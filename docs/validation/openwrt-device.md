# OpenWrt device validation

Date: 2026-11-06

## Status and evidence boundary

The operator ran an initial standalone binary smoke test on a BCM2711 device
running OpenWrt and reported the results below.

## Artifact identity

The tested static AArch64 musl artifact had SHA-256:

```text
caf38e598c8f73d0006693dd0329223dec1046c92254c3a830fc0393c5cd45d4
```

This matches the artifact inspected and tested on the development host.

## Successful smoke checks

The operator reported:

```text
selected backend: Aarch64Crc
selection mode: auto
AArch64 CRC backend compiled: yes
AArch64 CRC runtime support: yes
PMULL: no
CRC32C("123456789"): e3069283
```

This confirms, for the exercised path on this device:

- the standalone executable starts successfully;
- automatic runtime dispatch selects the AArch64 ACLE CRC32C backend;
- the accelerated backend was present in the build;
- the processor reports the required CRC runtime capability;
- the standard CRC32C known-answer vector is correct; and
- PMULL is not required for the selected backend.

## Remaining device validation

The following checks have not yet been reported from the device and remain
open:

- forced scalar versus forced AArch64 hardware result agreement;
- file checks spanning multiple 1 MiB read buffers;
- manifest creation and successful verification;
- manifest failure behavior for changed and missing files; and
- bounded resource measurements on the device.

The matching `aarch64_cortex-a72` OpenWrt package remains to be built and
validated.
