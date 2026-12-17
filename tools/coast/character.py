"""Sequential, cold-process character renders. See README for inputs."""
import base64, json, os, re, subprocess, sys, time
from pathlib import Path

root, exe, blender, icd = map(lambda s: Path(s).resolve(),sys.argv[1:5])
out=root/'comparison'
out.mkdir(exist_ok=True)
results={}
for key in ('eevee-plus','bhippi-renderer','cycles','eevee'):
    file=out/(key+'.png')
    env={**os.environ,'BEACON_BENCH':'1','RAYON_NUM_THREADS':'3'}
    env.pop('BHIPPI_EEVEE_SOFTWARE',None)
    spp='1' if key=='eevee-plus' else '64'
    dims=['960','720',spp]
    if key in ('cycles','eevee'):
        cmd=[blender,'-b','--factory-startup','-t','3','--python-exit-code','1']
        if key=='eevee':
            env.update(VK_DRIVER_FILES=str(icd), VK_ICD_FILENAMES=str(icd),
                       LP_NUM_THREADS='3',BHIPPI_EEVEE_SOFTWARE='1')
            cmd+=['--gpu-backend','vulkan']
        cmd+=['-P',Path(__file__).with_name('cycles.py'),'--',root,file,*dims]
        pattern=key.upper()+r' WALL ([0-9.]+)'
    else:
        cmd=[exe,root,key,file,*dims,'3']
        pattern=r'render ([0-9.]+) s'
    start=time.perf_counter()
    run=subprocess.run(cmd,env=env,capture_output=True,text=True,errors='replace')
    wall=time.perf_counter()-start
    if run.returncode or not file.exists():
        raise RuntimeError(run.stdout[-600:]+run.stderr[-600:])
    internal=float(re.search(pattern,run.stdout)[1])
    results[key]=dict(process=round(wall,3),render=round(internal,3),samples=int(spp))
    if key=='eevee':
        results[key]['device']=re.search(r'EEVEE DEVICE (.+)',run.stdout)[1]
    print(key,results[key],flush=True)
    (out/'timing.json').write_text(json.dumps(results,indent=2))

frames={k:'data:image/png;base64,'+base64.b64encode((out/(k+'.png')).read_bytes()).decode() for k in results}
template=Path(__file__).with_name('compare.html').read_text(encoding='utf8')
(out/'Fox.html').write_text(template.replace('TIMING_DATA',json.dumps(results)).replace('FRAME_DATA',json.dumps(frames)),encoding='utf8')
