# Debian Packaging

Build a local arm64 package:

```sh
packaging/deb/build-deb.sh
```

The script:

- refuses to build unless `dpkg --print-architecture` is `arm64`, unless
  `--force` is passed;
- runs `cargo build --release -p rpichecksum-cli`;
- installs the binary at `/usr/bin/rpichecksum`;
- installs the project README at `/usr/share/doc/rpichecksum/README.md`;
- writes `dist/rpichecksum_0.1.0_arm64.deb`;
- does not install the package system-wide.

Inspect the package without installing:

```sh
dpkg-deb -I dist/rpichecksum_0.1.0_arm64.deb
dpkg-deb -c dist/rpichecksum_0.1.0_arm64.deb
```
