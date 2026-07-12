#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

core="${RPICHECKSUM_BENCH_CORE:-3}"
target_ms="${RPICHECKSUM_BENCH_TARGET_MS:-300}"
rounds="${RPICHECKSUM_BENCH_ROUNDS:-5}"

if ! command -v taskset >/dev/null 2>&1; then
    echo "error: taskset is required to pin the benchmark to one CPU" >&2
    exit 1
fi

print_telemetry() {
    local label="$1"
    echo "== ${label} telemetry =="
    echo "kernel: $(uname -srmo)"
    echo "core: ${core}"

    if [[ -r /sys/devices/system/cpu/cpu"${core}"/cpufreq/scaling_cur_freq ]]; then
        echo "frequency_khz: $(</sys/devices/system/cpu/cpu"${core}"/cpufreq/scaling_cur_freq)"
    fi

    if [[ -r /sys/class/thermal/thermal_zone0/temp ]]; then
        echo "temperature_millic: $(</sys/class/thermal/thermal_zone0/temp)"
    elif command -v vcgencmd >/dev/null 2>&1; then
        echo "temperature: $(vcgencmd measure_temp)"
    fi

    grep -m1 '^Model' /proc/cpuinfo 2>/dev/null || true
    grep -m1 '^Features' /proc/cpuinfo 2>/dev/null || true
    echo
}

echo "== Building release benchmark test =="
cargo test --release -p rpichecksum-core pmull_folding_benchmark_matrix --no-run
echo

print_telemetry "before"

echo "== PMULL candidate matrix =="
echo "target_ms: ${target_ms}"
echo "rounds: ${rounds}"
taskset -c "$core" env \
    RPICHECKSUM_BENCH_TARGET_MS="$target_ms" \
    RPICHECKSUM_BENCH_ROUNDS="$rounds" \
    cargo test --release -p rpichecksum-core pmull_folding_benchmark_matrix -- \
        --ignored --nocapture --test-threads=1
echo

print_telemetry "after"
