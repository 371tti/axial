#!/usr/bin/env bash
set -uo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
log_dir="${AXIAL_TEST_LOG_DIR:-$script_dir/test-logs}"
max_refresh_hz="${AXIAL_MAX_REFRESH_HZ:-30}"
timestamp="$(date '+%Y%m%d-%H%M%S')-$$"
log_file="$log_dir/axial-diagnostic-${timestamp}.log"
started_at="$(date --iso-8601=seconds)"
self_test=0
self_test_duration=10
self_test_static=0
self_test_report="$log_dir/self-test-${timestamp}.json"

if [[ "${1:-}" == "--self-test" ]]; then
    self_test=1
    if [[ "${2:-}" == "--static" ]]; then
        self_test_static=1
        if [[ $# -gt 2 ]]; then
            printf 'Usage: %s [--self-test [duration-seconds] [--static]]\n' "$0" >&2
            exit 2
        fi
    else
        self_test_duration="${2:-10}"
    fi
    if [[ $# -gt 3 || ( $# -eq 3 && "${3:-}" != "--static" ) ]]; then
        printf 'Usage: %s [--self-test [duration-seconds] [--static]]\n' "$0" >&2
        exit 2
    fi
    if [[ $# -eq 3 ]]; then
        self_test_static=1
    fi
elif [[ $# -gt 0 ]]; then
    printf 'Usage: %s [--self-test [duration-seconds] [--static]]\n' "$0" >&2
    exit 2
fi

cd -- "$script_dir"
mkdir -p -- "$log_dir"

{
    printf 'Axial display diagnostic\n'
    printf 'Started: %s\n' "$started_at"
    printf 'Kernel: %s\n' "$(uname -srmo)"
    printf 'VT: %s\n' "${XDG_VTNR:-unknown}"
    printf 'Test case: %s\n' "${AXIAL_TEST_CASE:-manual}"
    printf 'Default refresh cap: %s Hz\n' "$max_refresh_hz"
    printf 'Selected outputs: %s\n' "${AXIAL_OUTPUTS-(all connected)}"
    printf 'Per-output refresh caps: %s\n' "${AXIAL_OUTPUT_REFRESH_HZ-(none)}"
    if (( self_test )); then
        printf 'Self-test duration: %s seconds\n' "$self_test_duration"
        if (( self_test_static )); then
            printf 'Self-test mode: static\n'
        else
            printf 'Self-test mode: continuous\n'
        fi
        printf 'Self-test JSON report: %s\n' "$self_test_report"
    fi
    printf 'Output layout: %s\n' "${AXIAL_OUTPUT_LAYOUT:-default}"
    printf 'Exit: Ctrl+Alt+Esc, or from another TTY run: pkill -TERM -x axial\n'
    if command -v nvidia-smi >/dev/null 2>&1; then
        printf 'NVIDIA GPU / driver:\n'
        nvidia-smi --query-gpu=name,driver_version --format=csv,noheader 2>&1 || true
    else
        printf 'nvidia-smi: unavailable\n'
    fi
    if command -v modinfo >/dev/null 2>&1; then
        printf 'NVIDIA kernel module: %s\n' "$(modinfo -F version nvidia 2>/dev/null || printf 'unavailable')"
    else
        printf 'modinfo: unavailable\n'
    fi
    printf 'Log file: %s\n' "$log_file"
    printf '\n--- cargo run (RUST_LOG=info) ---\n'
} | tee "$log_file"

if (( self_test )); then
    if (( self_test_static )); then
        RUST_LOG=info AXIAL_MAX_REFRESH_HZ="$max_refresh_hz" cargo run --features debug-test -- \
            --self-test --duration "$self_test_duration" --pattern diagnostic --readback --static \
            --report "$self_test_report" 2>&1 | tee -a "$log_file"
        pipeline_status=("${PIPESTATUS[@]}")
    else
        RUST_LOG=info AXIAL_MAX_REFRESH_HZ="$max_refresh_hz" cargo run --features debug-test -- \
            --self-test --duration "$self_test_duration" --pattern diagnostic --readback \
            --report "$self_test_report" 2>&1 | tee -a "$log_file"
        pipeline_status=("${PIPESTATUS[@]}")
    fi
else
    RUST_LOG=info AXIAL_MAX_REFRESH_HZ="$max_refresh_hz" cargo run 2>&1 | tee -a "$log_file"
    pipeline_status=("${PIPESTATUS[@]}")
fi
run_status="${pipeline_status[0]}"
tee_status="${pipeline_status[1]}"

if command -v journalctl >/dev/null 2>&1; then
    {
        printf '\n--- kernel log since %s ---\n' "$started_at"
    } | tee -a "$log_file"
    journalctl -k -b --since "$started_at" --no-pager 2>&1 | tee -a "$log_file" || true
else
    printf '\njournalctl: unavailable; kernel log not captured\n' | tee -a "$log_file"
fi

{
    printf '\n--- process exit ---\n'
    printf 'cargo run exit status: %s\n' "$run_status"
    printf 'Finished: %s\n' "$(date --iso-8601=seconds)"
} | tee -a "$log_file"

if (( run_status != 0 )); then
    exit "$run_status"
fi
exit "$tee_status"
