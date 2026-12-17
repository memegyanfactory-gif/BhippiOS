"""Sequential cold-process timings including startup, scene load and PNG output."""
import json, os, subprocess, sys, time
from pathlib import Path

root=Path(__file__).resolve().parent
exe,blender=sys.argv[1:3]
out=Path("target/coast-final")
out.mkdir(exist_ok=True,parents=True)
results={}
for mode in ("eevee-plus","bhippi-renderer","cycles"):
    png=out/(mode+".png")
    samples="1" if mode=="eevee-plus" else "64"
    args=[root/"Beacon",png,"960","640",samples]
    if mode=="cycles":
        cmd=[blender,"-b","-t","3","--python-exit-code","1","-P",root/"cycles.py","--",*args]
    else:
        cmd=[exe,args[0],mode,*args[1:],"3"]
    with (out/(mode+".log")).open("w") as f:
        t=time.perf_counter()
        subprocess.run(cmd,stdout=f,stderr=subprocess.STDOUT,check=True,env={**os.environ,"BEACON_BENCH":"1"})
        elapsed=time.perf_counter()-t
    if not png.is_file():raise RuntimeError(mode)
    results[mode]=round(elapsed,3)
    print(mode,elapsed,flush=True)
    (out/"seconds.json").write_text(json.dumps(results,indent=2))
