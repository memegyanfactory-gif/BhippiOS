"""bench.py [names]: Speeds of the open models. Kills its own server when the card has under 1000 MiB free."""
import subprocess, json, time, threading, urllib.request as u, glob, os, sys, re
home=os.path.expanduser("~").replace("\\","/")
exe=glob.glob(home+"/.cache/bhippi/llama-vulkan/**/llama-server.exe",recursive=True)[0]
m=glob.glob(home+"/.cache/huggingface/hub/models--unsloth--Qwen4-35B-A3B-GGUF/snapshots/*/UD-Q4_K_M/*-00001-of-*.gguf")[0]
OUT="D:/BhippiBuild/local-models/live"; P=18799; NW=0x08000000
free=lambda:int(subprocess.run(["nvidia-smi","--query-gpu=memory.free","--format=csv,noheader,nounits"],capture_output=True,text=True,creationflags=NW).stdout)
text="".join(f"def f{i}(a, b):\n    return a * {i} + b  # step {i*7%13}\n" for i in range(170))
def ask(prompt,n):
    b=json.dumps({"prompt":prompt,"n_predict":n,"temperature":0}).encode()
    return json.load(u.urlopen(u.Request(f"http://127.0.0.1:{P}/completion",b,{"Content-Type":"application/json"}),timeout=120))["timings"]
def run(name,spec):
    exe,m,lowp,extra=spec
    was=free()
    if was<6000: print(name,"skipped, only",was,"MiB free",flush=True); return
    extra=list(extra); at=extra.index("-fitt")+1
    extra[at]=str(int(extra[at])+max(0,10240-was))  # what other programs hold, the engine does not see
    log=open(OUT+"/bench-%s.log"%re.sub(r"\W","_",name),"w")
    p=subprocess.Popen([exe,"-m",m,"--no-mmproj","--host","127.0.0.1","--port",str(P),"-np","1","-lv","4"]+extra,stdout=log,stderr=log,creationflags=NW|(0x4000 if lowp else 0))
    low=[was]; on=[1]
    def watch():
        while on[0]:
            low[0]=min(low[0],free())
            if low[0]<1000: p.kill(); return
            time.sleep(.4)
    threading.Thread(target=watch,daemon=True).start()
    try:
        t=time.time()
        while True:
            try: u.urlopen(f"http://127.0.0.1:{P}/health",timeout=2); break
            except Exception:
                if p.poll() is not None or time.time()-t>150: print(name,"did not load; least free",low[0],flush=True); return
                time.sleep(.4)
        load=time.time()-t
        a=ask(text+"\n# What do these functions have in common? One paragraph:\n",70)
        b=ask(text+"\n# The first eight functions again, with type hints:\n",130)
        print(f"{name}: load {load:.0f}s | read {a['prompt_per_second']:.0f}/s | prose {a['predicted_per_second']:.1f}/s | code {b['predicted_per_second']:.1f}/s | free {was} -> least {low[0]}",flush=True)
    except Exception as e: print(name,"failed",e,"least free",low[0],flush=True)
    finally: on[0]=0; p.kill(); p.wait(); time.sleep(2)
def S(c,ub,fit,*x): return ["-c",str(c*1024),"-b","2048","-ub",str(ub),"-fit","on","-fitt",str(fit),*x]
K=["-ctk","q8_0","-ctv","q8_0"]
def M(c,ub,mib,share): return ["-c",str(c*1024),"-b","2048","-ub",str(ub),"-fit","off","-ngl","all","-cmoe","--moe-cache-mib",str(mib),"--moe-cache-cpu-share",share,*K]
T=["-t","8"]
D=lambda n:["--spec-type","draft-mtp","--spec-draft-n-max",str(n),"--spec-draft-n-ubatch","256"]
Q=S(64,1024,2200,*T,*D(2))
MIS=(glob.glob(home+"/.cache/huggingface/hub/models--unsloth--NemoChonk*/snapshots/*/*UD-Q2_K_XL*.gguf") or [""])[0]
MTP=(glob.glob(home+"/.cache/huggingface/hub/models--unsloth--NemoChonk*/snapshots/*/mtp-*Q8_0.gguf") or [""])[0]
NEW=glob.glob(home+"/.cache/bhippi/engine-try/*/llama-server.exe")+glob.glob(home+"/.cache/bhippi/engine/*/**/llama-server.exe",recursive=True)
NEW=NEW[-1] if NEW else exe
# name: (engine, model, below normal priority, arguments)
sets={"old low":(exe,m,True,Q),"old":(exe,m,False,Q),"new":(NEW,m,False,Q),"new mtp3":(NEW,m,False,S(64,1024,2200,*T,*D(3))),"new plain":(NEW,m,False,S(64,1024,1800,*T)),
"new 128K":(NEW,m,False,S(128,1024,2900,*K,*T,*D(2))),"new t12":(NEW,m,False,S(64,1024,2200,"-t","12",*D(2))),
"new none":(NEW,m,False,Q+["-lm","none"]),"old none":(exe,m,False,Q+["-lm","none"]),"none ub2048":(NEW,m,False,S(64,2048,3300,*T,*D(2),"-lm","none")),"none ub512":(NEW,m,False,S(64,512,2200,*T,*D(2),"-lm","none")),"none mtp3":(NEW,m,False,S(64,1024,2200,*T,*D(3),"-lm","none")),"none 128K":(NEW,m,False,S(128,1024,2900,*K,*T,*D(2),"-lm","none")),"none t12":(NEW,m,False,S(64,1024,2200,"-t","12",*D(2),"-lm","none")),"nano none":(NEW,MIS,False,S(64,1024,2200,*T,"-lm","none")),"nano":(NEW,MIS,False,S(64,1024,2200,*T)),"nano 32K":(NEW,MIS,False,S(32,1024,2200,*T)),"nano ub512":(NEW,MIS,False,S(64,512,2200,*T)),"nano t12":(NEW,MIS,False,S(64,1024,2200,"-t","12")),
"64K q8":(NEW,m,False,S(64,1024,2900,*K,*T,*D(3),"-lm","none")),"128K q8":(NEW,m,False,S(128,1024,2900,*K,*T,*D(3),"-lm","none")),"128K f16":(NEW,m,False,S(128,1024,2900,*T,*D(3),"-lm","none")),"nano mtp":(NEW,MIS,False,S(64,1024,2200,*T,"-md",MTP,*D(2))),"nano mtp cpu":(NEW,MIS,False,S(64,1024,2200,*T,"-md",MTP,"-ngld","0",*D(2))),"nano mtp moe":(NEW,MIS,False,S(64,1024,2200,*T,"-md",MTP,"-cmoed",*D(2)))}
if __name__=="__main__":
    import socket
    lock=socket.socket(); lock.bind(("127.0.0.1",18798))
    began=time.time()
    for n in (sys.argv[1:] or sets):
        if time.time()-began>520: print("out of time before",n); break
        run(n,sets[n])
