#!/usr/bin/env bash
set -euo pipefail

usage() {
    cat >&2 <<'USAGE'
usage: scripts/build-raw-musl.sh [REF]

Build a raw AArch64 musl rpichecksum binary from a committed git ref.
REF may be a branch, tag, or commit hash. Defaults to HEAD.

Output:
  dist/raw-musl/<short-commit>/rpichecksum

Environment:
  CC_aarch64_unknown_linux_musl  C compiler for the musl target; default musl-gcc
USAGE
}

if [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
    usage
    exit 0
fi

if [[ "$#" -gt 1 ]]; then
    usage
    exit 2
fi

target="aarch64-unknown-linux-musl"
package="rpichecksum-cli"
binary_name="rpichecksum"
ref="${1:-HEAD}"
cc="${CC_aarch64_unknown_linux_musl:-musl-gcc}"

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "${script_dir}/.." && pwd)"

cd "$repo_root"

if ! command -v cargo >/dev/null 2>&1; then
    echo "cargo is required" >&2
    exit 1
fi

if ! command -v rustup >/dev/null 2>&1; then
    echo "rustup is required to verify installed target ${target}" >&2
    exit 1
fi

if ! rustup target list --installed | grep -Fxq "$target"; then
    echo "rust target is not installed: ${target}" >&2
    echo "run: rustup target add ${target}" >&2
    exit 1
fi

if ! command -v "$cc" >/dev/null 2>&1; then
    echo "musl C compiler not found: ${cc}" >&2
    echo "install musl-tools or set CC_aarch64_unknown_linux_musl" >&2
    exit 1
fi

commit="$(git rev-parse --verify "${ref}^{commit}")"
short_commit="$(git rev-parse --short=12 "$commit")"
tmp_parent="$(mktemp -d "${TMPDIR:-/tmp}/rpichecksum-musl.XXXXXX")"
worktree="${tmp_parent}/worktree"

cleanup() {
    if [[ -d "${worktree}/.git" ]]; then
        git -C "$repo_root" worktree remove --force "$worktree" >/dev/null 2>&1 || true
    fi
    rm -rf "$tmp_parent"
}
trap cleanup EXIT

git worktree add --detach "$worktree" "$commit" >/dev/null

target_dir="${repo_root}/target/raw-musl/${short_commit}"
output_dir="${repo_root}/dist/raw-musl/${short_commit}"
mkdir -p "$target_dir" "$output_dir"

(
    cd "$worktree"
    export CC_aarch64_unknown_linux_musl="$cc"
    export CARGO_TARGET_DIR="$target_dir"
    cargo build --release --target "$target" -p "$package"
)

cargo_binary="${target_dir}/${target}/release/${binary_name}"
output_binary="${output_dir}/${binary_name}"
install -m 0755 "$cargo_binary" "$output_binary"

cat > "${output_dir}/build-info.txt" <<EOF
ref: ${ref}
commit: ${commit}
target: ${target}
package: ${package}
cc: ${cc}
cargo_binary: ${cargo_binary}
output_binary: ${output_binary}
EOF

echo "built raw musl binary:"
echo "$output_binary"
echo
echo "inspect with:"
echo "${script_dir}/inspect-binary.sh ${output_binary}"
