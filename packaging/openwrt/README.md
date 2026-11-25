# OpenWrt packaging

Packages a prebuilt static `rpichecksum` executable as `/usr/bin/rpichecksum`.

## Requirements

- OpenWrt SDK matching the device firmware release or snapshot and target.
- SDK host tools compatible with the build host architecture.
- An inspected, executable `aarch64-unknown-linux-musl` binary, supplied through
  `RPICHECKSUM_BINARY` as an absolute path.

## Hardware family settings

| Setting | Value |
| --- | --- |
| Hardware family | BCM2711, ARM64 Cortex-A72 |
| OpenWrt target | `bcm27xx/bcm2711` |
| Package architecture (`PKGARCH`) | `aarch64_cortex-a72` |
| Target dependency (`DEPENDS`) | `@TARGET_bcm27xx_bcm2711` |

Hardware CRC32C acceleration requires the AArch64 `crc32` CPU feature; runtime
selection falls back to scalar code when unavailable.

For another hardware family, update `PKGARCH` and the target dependency in
[Makefile](Makefile), and supply an SDK and executable matching its target and ABI.
