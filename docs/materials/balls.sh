#!/bin/bash
# Many materials on one sheet, by one page: balls.sh <columns> <cell> id id!size:0.3 … ; OUT=name, Q='more=words'
S="${OUTDIR:-.}"; cols=$1; cell=$2; shift 2; n=$#; rows=$(( (n+cols-1)/cols )); g=$(IFS=,; echo "$*")
BHIPPI_WAIT=${T:-112} timeout ${T:-115} python docs/vehicles/viewer/shot.py "$S/${OUT:-m}.png" "grid=$g&cols=$cols&cell=$cell&env=${ENV:-studio}&ui=0$Q" $((cols*cell)) $((rows*cell)) 2>&1 | grep -v " s$" | cut -c1-${W:-200} | tail -${L:-20}
