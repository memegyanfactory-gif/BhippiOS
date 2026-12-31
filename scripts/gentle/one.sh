#!/bin/bash
# one.sh <command …>: one heavy build or test at a time over all helpers; whoever came first goes first.
D=${BHIPPI_QUEUE:-/d/BhippiBuild/tools}; mkdir -p $D; L=$D/one.lock; Q=$D/one.queue; mkdir -p $Q; t=0
N=$(date +%s%N)-$$; cat /proc/$$/winpid > $Q/$N 2>/dev/null || echo 0 > $Q/$N
trap 'rm -f $Q/$N' EXIT INT TERM
alive(){ kill -0 "$1" 2>/dev/null || tasklist //FI "PID eq ${2:-0}" 2>/dev/null | grep -qi bash; }
while :; do
  F=$(ls $Q | sort | head -1)
  if [ "$F" = "$N" ]; then
    mkdir $L 2>/dev/null && break
    p=$(cat $L/pid 2>/dev/null); if [ -n "$p" ] && ! alive $p "$(cat $L/win 2>/dev/null)"; then rm -rf $L; continue; fi
  elif [ -n "$F" ] && ! alive ${F##*-} "$(cat $Q/$F 2>/dev/null)"; then rm -f $Q/$F; continue; fi
  sleep 2; t=$((t+2)); [ $((t%60)) = 0 ] && echo "waits for another build ($t s): $(cat $L/what 2>/dev/null)" >&2
done
echo $$ > $L/pid; cat /proc/$$/winpid > $L/win 2>/dev/null; echo "$*" | cut -c1-120 > $L/what
trap 'rm -rf $L; rm -f $Q/$N' EXIT INT TERM; rm -f $Q/$N
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-8}; "$@"
