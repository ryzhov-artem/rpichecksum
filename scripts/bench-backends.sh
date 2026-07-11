#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

bin="target/release/rpichecksum"

echo "== Building release rpichecksum =="
cargo build --release -p rpichecksum-cli
echo

sizes=(
    1024
    4096
    16384
    65536
    262144
    1048576
    4194304
    16777216
)

iterations=(
    32768
    16384
    4096
    512
    128
    32
    8
    2
)

for index in "${!sizes[@]}"; do
    size="${sizes[$index]}"
    iteration_count="${iterations[$index]}"

    echo "== Backend comparison: size=${size} iterations=${iteration_count} =="
    "$bin" bench --size "$size" --iterations "$iteration_count" --compare-backends
    echo
done
