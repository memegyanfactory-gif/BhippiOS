# quiet.sh [minutes]: waits until nobody else uses the graphics card or compiles, so a measurement is right and the
# weak power supply is not asked for two heavy jobs at once. Ends with 0 when it is quiet, 1 when it never was.
for _ in $(seq 1 $(( ${1:-20} * 3 ))); do
  busy=0
  for _ in 1 2 3 4; do
    u=$(nvidia-smi --query-gpu=utilization.gpu --format=csv,noheader,nounits | head -1)
    [ "${u:-0}" -gt 35 ] && busy=$((busy + 1))
    sleep 1
  done
  tasklist 2>/dev/null | grep -qiE "^(rustc|link|cl|ffmpeg)\.exe" && busy=4
  [ $busy -lt 3 ] && exit 0
  sleep 16
done
exit 1
