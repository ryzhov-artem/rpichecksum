#!/usr/bin/env bash
set -euo pipefail

target="aarch64-unknown-linux-musl"
profile="cm4-aarch64-crc"
package="rpichecksum-cli"
binary_name="rpichecksum"

usage() {
    cat >&2 <<'EOF'
usage: scripts/build-openwrt.sh SOURCE [options]

SOURCE (exactly one is required):
  --working-tree       Build the current checkout, recording clean/dirty state
  --ref GIT_REF        Build exactly one committed Git revision in a temporary worktree

Options:
  --musl-cc PATH       musl C compiler/linker (default: RPICHECKSUM_MUSL_CC or musl-gcc)
  --toolchain NAME     rustup toolchain name (default: rust-toolchain.toml)
  --output-root DIR    artifact root (default: dist/openwrt)
  --target-dir DIR     Cargo build directory (default: target/openwrt/<source>)

The selected Rust and Cargo must match the pinned channel. The build is
locked, offline, static, and requires the AArch64 ACLE CRC32C C backend.
EOF
}

mode=""
git_ref=""
musl_cc="${RPICHECKSUM_MUSL_CC:-}"
rust_toolchain="${RPICHECKSUM_RUST_TOOLCHAIN:-}"
output_root=""
target_dir=""

while [[ "$#" -gt 0 ]]; do
    case "$1" in
        --working-tree)
            [[ -z "$mode" ]] || { echo "select only one source mode" >&2; exit 2; }
            mode="working-tree"
            shift
            ;;
        --ref)
            [[ -z "$mode" ]] || { echo "select only one source mode" >&2; exit 2; }
            mode="ref"
            git_ref="${2:?--ref requires a Git revision}"
            shift 2
            ;;
        --musl-cc) musl_cc="${2:?--musl-cc requires a path}"; shift 2 ;;
        --toolchain) rust_toolchain="${2:?--toolchain requires a name}"; shift 2 ;;
        --output-root) output_root="${2:?--output-root requires a directory}"; shift 2 ;;
        --target-dir) target_dir="${2:?--target-dir requires a directory}"; shift 2 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "unknown argument: $1" >&2; usage; exit 2 ;;
    esac
done

[[ -n "$mode" ]] || { echo "select --working-tree or --ref GIT_REF" >&2; usage; exit 2; }

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(git -C "${script_dir}/.." rev-parse --show-toplevel)"
output_root="$(mkdir -p "${output_root:-${repo_root}/dist/openwrt}" && cd "${output_root:-${repo_root}/dist/openwrt}" && pwd)"

tmp_parent=""
source_root=""
temporary_worktree=0
cleanup() {
    if [[ "$temporary_worktree" -eq 1 ]]; then
        git -C "$repo_root" worktree remove --force "$source_root" >/dev/null 2>&1 || true
    fi
    if [[ -n "$tmp_parent" && -d "$tmp_parent" ]]; then
        rm -rf -- "$tmp_parent"
    fi
}
trap cleanup EXIT

if [[ "$mode" == "working-tree" ]]; then
    source_root="$repo_root"
    source_commit="$(git -C "$source_root" rev-parse HEAD)"
    source_short="$(git -C "$source_root" rev-parse --short=12 HEAD)"
    if [[ -n "$(git -C "$source_root" status --porcelain=v1 --untracked-files=normal)" ]]; then
        source_status="dirty"
    else
        source_status="clean"
    fi
else
    source_commit="$(git -C "$repo_root" rev-parse --verify "${git_ref}^{commit}")" || {
        echo "cannot resolve committed Git revision: $git_ref" >&2
        exit 2
    }
    source_short="$(git -C "$repo_root" rev-parse --short=12 "$source_commit")"
    source_status="clean"
    tmp_parent="$(mktemp -d "${TMPDIR:-/tmp}/rpichecksum-openwrt-ref.XXXXXX")"
    source_root="${tmp_parent}/source"
    git -C "$repo_root" worktree add --detach "$source_root" "$source_commit" >/dev/null
    temporary_worktree=1
    [[ "$(git -C "$source_root" rev-parse HEAD)" == "$source_commit" ]]
    [[ -z "$(git -C "$source_root" status --porcelain=v1 --untracked-files=normal)" ]]
fi

toolchain_file="${source_root}/rust-toolchain.toml"
# Older revisions predate the workspace pin.
if [[ ! -f "$toolchain_file" ]]; then
    toolchain_file="${repo_root}/rust-toolchain.toml"
fi
expected_version="$(sed -nE 's/^[[:space:]]*channel[[:space:]]*=[[:space:]]*"([0-9]+\.[0-9]+\.[0-9]+)"[[:space:]]*$/\1/p' "$toolchain_file")"
if [[ ! "$expected_version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "expected an exact Rust release in $toolchain_file" >&2
    exit 1
fi
rust_toolchain="${rust_toolchain:-$expected_version}"

if [[ -z "$musl_cc" ]]; then
    musl_cc="$(command -v musl-gcc || true)"
fi
[[ -n "$musl_cc" && -x "$musl_cc" ]] || {
    echo "musl compiler not found; install musl-tools or pass --musl-cc PATH" >&2
    exit 1
}
musl_cc="$(readlink -f "$musl_cc")"

for tool in rustup sha256sum stat git; do
    command -v "$tool" >/dev/null || { echo "required tool missing: $tool" >&2; exit 1; }
done
command -v cargo >/dev/null || { echo "cargo is required" >&2; exit 1; }
command -v rustc >/dev/null || { echo "rustc is required" >&2; exit 1; }

rust_version="$(rustc "+${rust_toolchain}" --version | awk '{print $2}')"
cargo_version="$(cargo "+${rust_toolchain}" --version | awk '{print $2}')"
[[ "$rust_version" == "$expected_version" ]] || {
    echo "rustc ${expected_version} required, found ${rust_version} in ${rust_toolchain}" >&2
    exit 1
}
[[ "$cargo_version" == "$expected_version" ]] || {
    echo "cargo ${expected_version} required, found ${cargo_version} in ${rust_toolchain}" >&2
    exit 1
}
rustup target list --installed --toolchain "$rust_toolchain" | grep -Fxq "$target" || {
    echo "Rust target not installed for ${rust_toolchain}: ${target}" >&2
    echo "run: rustup target add --toolchain ${rust_toolchain} ${target}" >&2
    exit 1
}

cc_machine="$("$musl_cc" -dumpmachine)"
[[ "$cc_machine" == aarch64* ]] || {
    echo "musl compiler is not an AArch64 compiler: ${cc_machine}" >&2
    exit 1
}
RUSTUP_TOOLCHAIN="$rust_toolchain" "${script_dir}/check-release-version.sh" "$source_root"

source_id="${source_short}-${source_status}"
build_stamp="$(date -u +%Y%m%dT%H%M%SZ)"
artifact_dir="${output_root}/${target}/${profile}/${source_id}/${build_stamp}"
mkdir -p "$artifact_dir"
target_dir="$(mkdir -p "${target_dir:-${repo_root}/target/openwrt/${source_id}}" && cd "${target_dir:-${repo_root}/target/openwrt/${source_id}}" && pwd)"

source_epoch="$(git -C "$source_root" show -s --format=%ct "$source_commit")"
export SOURCE_DATE_EPOCH="$source_epoch"
export CARGO_TARGET_DIR="$target_dir"
export CC_aarch64_unknown_linux_musl="$musl_cc"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER="$musl_cc"
export RPICHECKSUM_REQUIRE_AARCH64_CRC=1
export RUSTFLAGS="-C target-cpu=generic -C target-feature=+crt-static"
unset CARGO_ENCODED_RUSTFLAGS

(
    cd "$source_root"
    env -u CFLAGS -u HOST_CFLAGS -u TARGET_CFLAGS \
        -u CFLAGS_aarch64_unknown_linux_musl -u "CFLAGS_${target}" \
        -u "CC_${target}" -u CRATE_CC_NO_DEFAULTS \
        cargo "+${rust_toolchain}" build \
        --locked --offline --release --target "$target" -p "$package"
)

cargo_binary="${target_dir}/${target}/release/${binary_name}"
[[ -x "$cargo_binary" ]] || { echo "built binary missing: $cargo_binary" >&2; exit 1; }
artifact_binary="${artifact_dir}/${binary_name}"
install -m 0755 "$cargo_binary" "$artifact_binary"

git -C "$source_root" status --porcelain=v1 --untracked-files=normal > "${artifact_dir}/source-status.txt"
(
    cd "$source_root"
    while IFS= read -r -d '' source_file; do
        sha256sum -- "$source_file"
    done < <(git ls-files --cached --others --exclude-standard -z | LC_ALL=C sort -z)
) > "${artifact_dir}/source-files.sha256"
source_state_sha256="$(sha256sum "${artifact_dir}/source-files.sha256" | awk '{print $1}')"
binary_bytes="$(stat -c %s "$artifact_binary")"
binary_sha256="$(sha256sum "$artifact_binary" | awk '{print $1}')"
cc_version="$("$musl_cc" --version | sed -n '1p')"
rust_verbose="$(rustc "+${rust_toolchain}" --version --verbose | tr '\n' ';')"
cargo_verbose="$(cargo "+${rust_toolchain}" --version --verbose | tr '\n' ';')"
musl_provenance="${RPICHECKSUM_MUSL_PROVENANCE:-${musl_cc}}"

{
    printf 'build_timestamp_utc=%s\n' "$build_stamp"
    printf 'source_mode=%s\n' "$mode"
    printf 'source_ref=%s\n' "${git_ref:-working-tree}"
    printf 'source_commit=%s\n' "$source_commit"
    printf 'source_status=%s\n' "$source_status"
    printf 'source_state_sha256=%s\n' "$source_state_sha256"
    printf 'source_date_epoch=%s\n' "$source_epoch"
    printf 'target=%s\n' "$target"
    printf 'device_profile=%s\n' "$profile"
    printf 'rust_toolchain=%s\n' "$rust_toolchain"
    printf 'rust=%s\n' "$rust_verbose"
    printf 'cargo=%s\n' "$cargo_verbose"
    printf 'c_compiler=%s\n' "$musl_cc"
    printf 'c_compiler_machine=%s\n' "$cc_machine"
    printf 'c_compiler_version=%s\n' "$cc_version"
    printf 'musl_provenance=%s\n' "$musl_provenance"
    printf 'rustflags=%s\n' "$RUSTFLAGS"
    printf 'c_scalar_flags=%s\n' '-march=armv8-a'
    printf 'c_accelerated_flags=%s\n' '-march=armv8-a+crc (accelerated C unit only)'
    printf 'global_optional_cpu_features=%s\n' 'none'
    printf 'binary_bytes=%s\n' "$binary_bytes"
    printf 'binary_sha256=%s\n' "$binary_sha256"
} > "${artifact_dir}/build-info.txt"

(
    cd "$artifact_dir"
    sha256sum "$binary_name" > SHA256SUMS
)

"${script_dir}/inspect-openwrt-binary.sh" "$artifact_binary" | tee "${artifact_dir}/inspection.txt"

echo
echo "OpenWrt artifact built:"
echo "$artifact_binary"
echo "metadata: ${artifact_dir}/build-info.txt"
echo "checksum: ${artifact_dir}/SHA256SUMS"
