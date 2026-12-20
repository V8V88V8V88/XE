#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

runs="${RUNS:-5}"
xe="${XE:-xe}"
python="${PYTHON:-python3}"
build="$(mktemp -d)"
trap 'rm -rf "$build"' EXIT

median() {
    sort -n | awk '{ value[NR] = $1 } END { print value[int((NR + 1) / 2)] }'
}

time_ms() {
    "$python" -c '
import subprocess, sys, time
start = time.perf_counter()
code = subprocess.run(sys.argv[1:], stdout=subprocess.DEVNULL).returncode
print(round((time.perf_counter() - start) * 1000))
sys.exit(code)
' "$@"
}

samples() {
    local name="$1"
    shift
    local all="" one
    for _ in $(seq "$runs"); do
        if ! one=$(time_ms "$@"); then
            echo "$name: '$*' failed while being timed" >&2
            return 1
        fi
        all+="$one"$'\n'
    done
    printf '%s' "$all" | median
}

output_of() {
    local name="$1"
    shift
    if ! "$@" > "$build/$name.out"; then
        echo "$name: '$*' failed" >&2
        exit 1
    fi
}

echo "$("$xe" --version), $("$python" --version), $runs runs each, median shown"
echo
echo "| Program | XE | Python | Speedup |"
echo "|---|---:|---:|---:|"

for source in benchmarks/*.xe; do
    name=$(basename "$source" .xe)
    if ! "$xe" compile "$source" -o "$build/$name" > "$build/$name.log" 2>&1; then
        cat "$build/$name.log" >&2
        exit 1
    fi
    output_of "$name.xe" "$build/$name"
    output_of "$name.py" "$python" "benchmarks/$name.py"
    if ! cmp -s "$build/$name.xe.out" "$build/$name.py.out"; then
        echo "$name: XE and Python print different results" >&2
        exit 1
    fi
    xe_ms=$(samples "$name" "$build/$name")
    python_ms=$(samples "$name" "$python" "benchmarks/$name.py")
    speedup=$(awk -v p="$python_ms" -v x="$xe_ms" 'BEGIN { printf "%.1fx", p / (x > 0 ? x : 1) }')
    echo "| $name | $xe_ms ms | $python_ms ms | $speedup |"
done
