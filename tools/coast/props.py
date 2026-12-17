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
    print(name,args.get("file",""),flush=True)
    return json.loads(response["result"]["content"][0]["text"])

def prop(name,outline,segments,color):
    stem="assets/models/"+name
    call("model_run",file=stem+".model.txt",keep_steps=0,commands=[
        f"lathe position=[0,0,0] outline={outline} segments={segments}"])
    call("paint_run",file=stem+".paint.txt",keep_steps=0,resolution=128,commands=[
        "uv_unwrap resolution=128",f"layer_add_fill name=finish base_color={color} roughness=0.67"])

try:
    prop("beacon-cap",[0,0,1.13,0,1.13,.09,1.08,.15,.89,.18,.64,.47,.25,.69,.11,.77,.085,.92,0,.94],32,[.53,.075,.04])
    prop("fir",[0,0,.88,0,1,.08,.78,.19,.7,.26,.56,.45,.3,.66,0,1],9,[.032,.21,.147])
    def relief(name,commands,layers,res):
        stem='assets/models/'+name
        call("model_run",file=stem+".model.txt",keep_steps=0,commands=commands)
        call("paint_run",file=stem+".paint.txt",keep_steps=0,resolution=res,commands=[f"uv_unwrap resolution={res}"]+(["bake"] if name=="basalt" else [])+layers)
        gate=call("asset_inspect",file=stem+".glb")["gate"]
        if not gate["passed"]: raise ValueError(gate)
    relief('basalt',[
        "lathe position=[0,0,0] outline=[0,0,.73,0,.98,.12,.92,.36,1,.55,.81,.7,.78,.87,.45,.99,0,1] segments=13",
        "subdivide levels=1","relief stone=0.14 wave=0", f"move_faces faces={list(range(390))} by=[0,0,.1385]"],[
        "layer_add_fill name=basalt base_color=[0.16,0.18,0.21] roughness=0.81",
        "layer_add_fill name=ochre base_color=[0.49,0.39,0.29] roughness=0.83",
        "mask_generator layer=ochre kind=grunge scale=7 amount=0.46 softness=0.16",
        "layer_add_fill name=salt base_color=[0.74,0.71,0.61] roughness=0.7",
        "mask_generator layer=salt kind=grunge scale=46 amount=0.35 softness=0.24",
        "layer_add_fill name=cracks base_color=[0.06,0.07,0.09] roughness=0.88",
        "mask_generator layer=cracks kind=grunge scale=24 amount=0.43 softness=0.19"],512)
    relief('swell',["grid position=[0,0,0] size=1 columns=72 rows=72",f"extrude faces={list(range(72*72))} distance=.012","fill edge=10512","relief stone=0 wave=0.004"],[
        "layer_add_fill name=sea base_color=[0.035,0.31,0.38] roughness=0.09"],512)
    prop("cairn",[0,0,.78,0,.99,.28,.93,.61,.52,.94,.21,1,0,1],7,[.31,.337,.389])
    prop("headland",[0,0,1,0,.8,.22,.61,.31,.37,.69,.22,.83,0,1],10,[.40,.62,.74])
finally:
    process.stdin.close()
    process.wait(timeout=20)
