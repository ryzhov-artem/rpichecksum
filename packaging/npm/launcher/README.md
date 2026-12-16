# @artemryzhov/rpichecksum

CRC32C checksums and file manifests for Linux. Use Node.js 22.15+ on the 22.x line or Node.js 24+ with npm
and optional dependencies enabled. The prebuilt packages target Amazon
Linux 2023 userspace on native arm64 and x64 with glibc 2.34.
Other platforms and distributions are outside this test matrix.

```sh
npm install --ignore-scripts --include=optional @artemryzhov/rpichecksum@0.1.4
./node_modules/.bin/rpichecksum info
printf %s 123456789 | ./node_modules/.bin/rpichecksum crc32c -
```

Expect e3069283. Read crc32c_backend in info for the selected kernel.
CRC32C detects accidental corruption and provides no authentication.

The launcher executes the matching optional binary directly. Installation
requires no compiler, privileged operation or install script.
