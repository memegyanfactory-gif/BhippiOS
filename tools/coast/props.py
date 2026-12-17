"""Create the custom props in an isolated Bhippi game folder using the local game tools."""
import json, subprocess, sys
from pathlib import Path


root=Path(sys.argv[1]).resolve()
root.mkdir(parents=True,exist_ok=True)
exe=Path(sys.argv[2]).resolve()
process=subprocess.Popen([str(exe),"--game-mcp"],cwd=root,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding="utf8")
def call(name,**args):
    request={"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}}
    process.stdin.write(json.dumps(request)+"\n")
    process.stdin.flush()
    response=json.loads(process.stdout.readline())
    if "error" in response or response["result"].get("isError"):
        raise RuntimeError(str(response)[:700])
    print(name,args["file"],flush=True)

def prop(name,outline,segments,color):
    stem="assets/models/"+name
    call("model_run",file=stem+".model.txt",keep_steps=0,commands=[
        f"lathe position=[0,0,0] outline={outline} segments={segments}"])
    call("paint_run",file=stem+".paint.txt",keep_steps=0,resolution=128,commands=[
        "uv_unwrap resolution=128",f"layer_add_fill name=finish base_color={color} roughness=0.67"])

try:
    prop("beacon-cap",[0,0,1.13,0,1.13,.09,1.08,.15,.89,.18,.64,.47,.25,.69,.11,.77,.085,.92,0,.94],32,[.53,.075,.04])
    prop("fir",[0,0,.88,0,1,.08,.78,.19,.7,.26,.56,.45,.3,.66,0,1],9,[.032,.21,.147])
    prop("cairn",[0,0,.78,0,.99,.28,.93,.61,.52,.94,.21,1,0,1],7,[.31,.337,.389])
    prop("headland",[0,0,1,0,.8,.22,.61,.31,.37,.69,.22,.83,0,1],10,[.40,.62,.74])
finally:
    process.stdin.close()
    process.wait(timeout=20)
