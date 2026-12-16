#!/usr/bin/env bash
# Run from the repository root. The CLI must resolve the packaged core by version.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export CARGO_TARGET_DIR="$tmp/target"
cargo test --locked --workspace
for crate in rpichecksum-core rpichecksum-cli; do
  cargo package --locked --allow-dirty -p "$crate" --list
done
cargo package --locked --allow-dirty --workspace
cargo publish --dry-run --locked --allow-dirty --workspace

cd "$tmp"
for file in target/package/*.crate; do
  sha256sum "$file"
  tar -xzvf "$file"
done
core=rpichecksum-core-0.1.4
cli=rpichecksum-cli-0.1.4
for file in build.rs c/{crc32c_scalar.c,crc32c_aarch64.c,crc32c_x86_sse42.c,rpichecksum_crc32c.h}; do
  test -s "$core/$file"
done
cargo vendor --locked --versioned-dirs --manifest-path "$core/Cargo.toml" vendor >/dev/null
hash=$(sha256sum "target/package/$core.crate" | cut -d' ' -f1)
grep -q "$hash" "$cli/Cargo.lock"
mv "$core" vendor/
printf '{"files":{},"package":"%s"}\n' "$hash" > "vendor/$core/.cargo-checksum.json"
mkdir -p consumer/src
cat > consumer/Cargo.toml <<'TOML'
[package]
name = "consumer"
version = "0.0.0"
edition = "2021"
[dependencies]
rpichecksum-core = "=0.1.4"
TOML
cat > consumer/src/main.rs <<'RUST'
use rpichecksum_core::{crc32c, crc32c_with_seed};
fn main() {
    let v = b"123456789";
    assert_eq!(crc32c(v), 0xe3069283);
    for i in 0..=v.len() {
        assert_eq!(crc32c_with_seed(crc32c(&v[..i]), &v[i..]), 0xe3069283);
    }
}
RUST
export CARGO_HOME="$tmp/home" CARGO_TARGET_DIR="$tmp/consumer-target"
mkdir "$CARGO_HOME"
cat > "$CARGO_HOME/config.toml" <<EOF
[source.crates-io]
replace-with = "fixture"
[source.fixture]
directory = "$tmp/vendor"
EOF
cargo run --offline --manifest-path consumer/Cargo.toml
cargo install --offline --locked --path "$cli" --root "$tmp/prefix"
bin="$tmp/prefix/bin/rpichecksum"
"$bin" --version | grep -F 0.1.4
"$bin" info
printf %s 123456789 | "$bin" crc32c - | grep -Ex 'e3069283[[:space:]]+-'
RPICHECKSUM_BACKEND=scalar "$bin" info | grep -ix 'crc32c_backend: scalar'
