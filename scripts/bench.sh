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
    local start end
    start=$(date +%s%N)
    "$@" > /dev/null
    end=$(date +%s%N)
    echo $(( (end - start) / 1000000 ))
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
    if [ "$("$build/$name")" != "$("$python" "benchmarks/$name.py")" ]; then
        echo "$name: XE and Python print different results" >&2
        exit 1
    fi
    xe_ms=$(for _ in $(seq "$runs"); do time_ms "$build/$name"; done | median)
    python_ms=$(for _ in $(seq "$runs"); do time_ms "$python" "benchmarks/$name.py"; done | median)
    speedup=$(awk -v p="$python_ms" -v x="$xe_ms" 'BEGIN { printf "%.1fx", p / (x > 0 ? x : 1) }')
    echo "| $name | $xe_ms ms | $python_ms ms | $speedup |"
done
