#!/bin/bash
# gentle.sh <log> <cargo arguments …>: one build or test, in one queue with every other chat's, two jobs, the lowest
# priority, a third of the threads. Run it in the folder that is to be built; CARGO_TARGET_DIR says where to.
H=$(cd "$(dirname "$0")" && pwd -W 2>/dev/null || pwd); L=$1; shift; export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}
bash "$H/one.sh" python "$H/light.py" cargo "$@" > "$L" 2>&1; c=$?
echo "ended with $c at $(date +%T)" >> "$L"
grep "^test result\|^error\|FAILED\|panicked\|ended with" "$L" | cut -c1-200 | tail -12; exit $c
