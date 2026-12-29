# talks.sh <model id> <talk>...: real chats in the app, one after the other, then every tool call of them.
# Nothing else may be compiling or using the graphics card, or the speeds are wrong.
M="$1"; shift
cd "$(dirname "$0")"
L="${CARGO_TARGET_DIR:-D:/BhippiBuild/local-models}/live"
for t in "$@"; do
  LIVE_NAME=$M-$t BHIPPI_SMOKE_SAY_LIMIT=${SAY_LIMIT:-900} BHIPPI_QUIET=1 BHIPPI_SMOKE_MODEL=$M LIVE_LIMIT=${LIVE_LIMIT:-1500} \
    python live.py talks/$t.json > "$L/print-$M-$t.txt" 2>&1
  echo "$M $t: $?"
done
for t in "$@"; do python calls.py "$L/runs/$M-$t"; done
