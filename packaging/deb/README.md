# Debian Packaging

Build a local arm64 package:

```sh
packaging/deb/build-deb.sh
```

The script:

- refuses to build unless `dpkg --print-architecture` is `arm64`, unless
  `--force` is passed;
- reads the Debian package version from `cargo pkgid -p rpichecksum-cli`;
- runs `cargo build --release -p rpichecksum-cli`;
- installs the binary at `/usr/bin/rpichecksum`;
- installs the project README, Raspberry Pi validation note, Debian copyright,
  and compressed Debian changelog under `/usr/share/doc/rpichecksum/`;
- writes `dist/rpichecksum_<cargo-version>_arm64.deb`;
- does not install the package system-wide.

Inspect the package without installing:

```sh
dpkg-deb -I dist/rpichecksum_0.1.3_arm64.deb
dpkg-deb -c dist/rpichecksum_0.1.3_arm64.deb
```

Run the safe smoke test. This extracts the package into a temporary directory
and runs the packaged binary without touching the system installation:

```sh
packaging/deb/smoke-install.sh --extract-only dist/rpichecksum_0.1.3_arm64.deb
```

On a disposable Raspberry Pi target, run a real install/remove smoke test:

```sh
sudo packaging/deb/smoke-install.sh --system dist/rpichecksum_0.1.3_arm64.deb
```
