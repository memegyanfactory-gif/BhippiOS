"""Generate the fixed-seed Beacon Reach scene in an existing props folder."""
import json, math, random, sys
from pathlib import Path
from math import sin,cos,pi
root=Path(sys.argv[1])
random.seed(42)
u=random.uniform
choose=random.choice
entities=[]
def quat(x=0,y=0,z=0):
    a,b,c=map(lambda t: math.radians(t)/2,(x,y,z))
    return [sin(a)*cos(b)*cos(c)+cos(a)*sin(b)*sin(c),cos(a)*sin(b)*cos(c)-sin(a)*cos(b)*sin(c),cos(a)*cos(b)*sin(c)-sin(a)*sin(b)*cos(c),cos(a)*cos(b)*cos(c)+sin(a)*sin(b)*sin(c)]
def rgb(h):
    return [v/255 for v in bytes.fromhex(h)]
def add(name,position,scale=(1,1,1),rotation=(0,0,0),**parts):
    idx=len(entities)+1
    parts['transform']=dict(translation=position,scale=scale,rotation=quat(*rotation))
    entities.append(dict(name=f'{name}-{idx}',id=idx,components=parts))
def shape(kind,tag,p,s,h,rot=(0,0,0),rough=.78,glow=(0,0,0)):
    if tag in ['Ripple','Glint']:return
    if kind=='cairn':kind='basalt'
    if kind in ['fir','basalt','swell','beacon-cap','headland']:
        mesh=dict(model='assets/models/'+kind+'.glb',tint=rgb(h)+[1])
    else:
        mesh=dict(primitive=kind,surface=dict(color=rgb(h)+[1],roughness=rough,emissive=glow))
    add(tag,p,s,rot,mesh=mesh)
def box(*args,**kw):shape('cube',*args,**kw)
def cyl(*args,**kw):shape('cylinder',*args,**kw)
red='bc3b26'; ivory='fff0ce'; navy='193549'; copper='c77b42'; wood='835439'
add('Camera',(10,8.6,22),rotation=(-10.1,24.45,0),camera=dict(fov=45,far=500))
add('Golden Sun',(0,12,0),rotation=(-28,-55,0),light=dict(kind='directional',color=[1,.69,.43],intensity=2.8,shadows=True))
add('Marine sky',(0,0,0),sky=dict(top=rgb('3b658c'),horizon=rgb('d5b5a2'),ground=rgb('53889b'),ambient=.85,sun_disc=True),environment=dict(atmosphere=True,haze_distance=148))
box('Sea',(0,-.36,0),(410,.4,410),'0a3647',rough=.1)
for i in range(-2,3):
    for j in range(-2,2):
        shape('swell','Sea swell',(i*13,-.156,j*13),(13,13,13),'ffffff')
add('Fresnel beacon',(-1.13,10.1,-.29),rotation=(-6,-73,0),light=dict(kind='spot',color=[1,.68,.27],intensity=130,range=27,inner_angle=4,outer_angle=8,shadows=True))
for i in range(460):
    x,z=u(-28,27),u(-29,11)
    if (x/7)**2+(z/5)**2<1:continue
    box('Ripple',(x,u(.003,.026),z),(u(.14,1.65),.007,u(.017,.095)),choose(['248e97','60b6af','166882','339fa8','a2d6ca']),(0,u(11,32),0))
# Stepped sandstone and a wind-swept turf cap.
cyl('Basalt shelf',(0,1.39,0),(12.4,2.78,9.1),'514f52')
cyl('Moss lip',(0,2.81,0),(12.7,.30,9.35),'889643')
cyl('Turf',(0,2.96,0),(12.36,.15,9.06),'a4af4d')
for i in range(53):
    a=2*pi*i/53
    x,z=6.06*cos(a),4.37*sin(a)
    h=u(2.25,2.98)
    shape('cairn','Cliff',(x,-.18,z),(u(.65,1.34),(h+.18)*.78,u(.68,1.1)),choose(['ffd9b9','c2b4af','e6be9c','9c9ca6']),(0,u(0,360),0))
    if i%3:
        shape('cairn','Foreshore',(x*1.17,-.22,z*1.2),(u(.5,1.18),u(.5,1.6),u(.4,1.2)),choose(['b3b7c1','978e8b','cdc0ad']),(0,u(0,360),0))
    for j in range(2):
        cyl('Foam',(x*1.25+u(-.55,.55),u(.015,.039),z*1.3+u(-.5,.5)),(u(.33,1.32),.018,u(.19,.51)),choose(['b3ede2','92dcd4','e2f5e5']),(0,u(-60,60),0))
for i in range(45):
    a=u(0,2*pi);r=u(1.26,1.7)
    shape('cairn','Tide rock',(6.25*r*cos(a),-.27,4.6*r*sin(a)),(u(.24,.81),u(.3,.96),u(.3,.77)),'bac1cd',(0,u(0,360),0))
# Lighthouse masonry, gallery balusters, lantern glazing and finial.
tx,tz=-2.1,0
def ring(y,w,h,color):
    cyl('Lighthouse',(tx,y,tz),(w,h,w),color)
for y,w,h,col in [(3.22,3.12,.39,'706058'),(3.5,2.87,.22,ivory),(4.19,2.65,1.2,ivory),(5.28,2.54,1.02,red),(6.36,2.44,1.15,ivory),(7.42,2.33,1.0,red),(8.41,2.22,1.0,ivory),(8.99,2.49,.2,navy),(9.17,3.22,.18,navy),(9.31,2.15,.17,red),(9.94,1.82,1.15,navy),(10.57,2.13,.17,navy),(11.67,.095,.57,copper),(11.95,.22,.18,copper)]:
    ring(y,w,h,col)
shape('beacon-cap','Copper dome',(tx,10.64,tz),(1,1,1),'ffffff')
for i in range(16):
    a=i*pi/8
    cyl('Baluster',(tx+1.49*sin(a),9.58,tz+1.49*cos(a)),(.052,.69,.052),navy)
    for y in [9.59,9.91]:
        box('Rail',(tx+1.465*sin(a+pi/16),y,tz+1.465*cos(a+pi/16)),(.6,.043,.048),navy,(0,math.degrees(a+pi/16),0))
    box('Lantern glass',(tx+.91*sin(a),9.96,tz+.91*cos(a)),(.30,.91,.035),'ffbd57',(0,math.degrees(a),0),.32,(6,2.1,.35))
for y,r in [(4.21,1.335),(6.4,1.226),(8.35,1.12)]:
    for deg in [0,90,180,270]:
        a=math.radians(deg)
        for thick,w,h,col in [(0,.49,.79,navy),(.04,.335,.63,'76b0b1'),(.07,.045,.66,ivory),(.075,.34,.043,ivory)]:
            box('Porthole',(tx+(r+thick)*sin(a),y,tz+(r+thick)*cos(a)),(w,h,.084),col,(0,deg,0))
box('Entry',(tx,3.86,1.37),(.84,1.63,.17),navy)
box('Door',(tx,3.8,1.47),(.66,1.45,.06),'aa472f')
for i in range(5):box('Path',(tx+.16*i,3.065,1.78+i*.47),(1.13,.08,.44),'d6c493',(0,-17,0))
# Keeper houses, overlapping roof boards, chimney flashings, and shutters.
def house(x,z,k):
    def part(tag,p,s,col,rot=(0,0,0)):
        box(tag,(x+p[0]*k,3.04+p[1]*k,z+p[2]*k),tuple(t*k for t in s),col,rot)
    part('Limewash',(0,.83,0),(3,1.65,2.18),'ffe0a6')
    for i in range(9):
        part('Gable',(0,1.67+i*.088,0),(3,.095,2.18-i*.236),'f4d49e')
    for side in (-1,1):
        part('Roof',(0,2.02,.62*side),(3.56,.14,1.61),red,(35*side,0,0))
        for i in range(19):
            part('Standing seam',(-1.71+i*.19,2.113,.62*side),(.034,.055,1.63),'e66939',(35*side,0,0))
        part('Eaves',(0,1.58,1.285*side),(3.64,.11,.12),navy)
    part('Ridge',(0,2.523,0),(3.66,.13,.15),'812925')
    part('Chimney',(.94,2.52,-.38),(.38,1.32,.4),'c76641')
    part('Coping',(.94,3.16,-.38),(.51,.14,.51),ivory)
    part('Hatch',(0,.67,1.111),(.54,1.35,.1),'206164')
    for side in (-1,1):
        for zz,w,h,col in [(1.12,.67,.76,navy),(1.17,.52,.57,'7ac5c5'),(1.21,.055,.6,ivory),(1.22,.58,.054,ivory)]:
            part('Window',(side*.94,.91,zz),(w,h,.07),col)
        part('Sill',(side*.94,.48,1.19),(.78,.075,.19),ivory)
        part('Shutter',(1.52*side,.85,0),(.09,.81,.71),'205365')
house(1.55,.5,1)
house(2.68,-1.88,.77)
# Windbreak of pines.
for x,z,k in [(-4.35,-.1,2.7),(-4.82,1.16,1.5),(-3.55,1.57,1.45),(-4.14,-1.84,3.3),(-2.88,-2.9,2.5),(-1.1,-2.45,2.8),(.32,-2.9,2.2),(4.44,-.96,2.88),(4.82,.07,2.1),(4.29,1.23,1.94),(3.56,2.4,1.44),(-.08,2.5,1.42)]:
    cyl('Trunk',(x,3.03+k*.22,z),(.082*k,.44*k,.082*k),wood)
    for i in range(4):
        r=k*(.305-.046*i)
        shape('fir','Pine',(x,3.04+k*(.17+.16*i),z),(r,k*.39,r),['b1d5db','d8ecce','e4ffbf','ffffd2'][i],(0,u(0,360),0))
# Grass blades, wildflowers and a coastal fence.
for i in range(90):
    a=u(-.58,3.77)
    x,z=5.72*cos(a),4.05*sin(a)
    if -1.8<x<-.45:continue
    for j in [-1,1]:
        box('Grass',(x+j*.05,3.125,z),(.039,u(.12,.32),.06),choose(['557f37','80a236','d5d766']),(0,0,j*29))
    if i%3==0:box('Poppy',(x,3.244,z),(.13,.11,.13),choose(['fff7b5','fa8a37','f64a26']),(0,u(0,90),14))
for i in range(7):
    x=.14+i*.48
    box('Fence',(x,3.32,3.28-.17*x),(.08,.62,.08),ivory)
for y in [3.25,3.49]:box('Fence rail',(1.585,y,3.01),(3.03,.07,.068),ivory,(0,9.65,0))
# Timber landing, mooring posts, striped floats, and a ladder.
for j in range(25):
    z=5.08+j*.153
    box('Pier plank',(.98,.66,z),(1.6,.11,.145),choose(['a66a41','b77948','c68b54','bf8759']))
for x in [.34,1.62]:
    box('Stringer',(x,.53,6.9),(.14,.2,3.9),wood)
    for j in range(5):
        z=5.15+j*.87
        cyl('Mooring post',(x,.55,z),(.165,1.34,.165),'694736')
        cyl('Rope binding',(x,1.07,z),(.18,.115,.18),'d6b681')
        cyl('End grain',(x,1.225,z),(.149,.018,.149),'d4a274')
    box('Ladder stile',(x,.0+1.97,5.15),(.07,2.88,.11),wood,(-12,0,0))
for i in range(10):
    box('Rung',(.98,.84+i*.247,5.39-i*.053),(1.28,.082,.111),'dbab65')
for x,z in [(4.73,6.2),(6.7,4.4),(-5.9,6.8)]:
    cyl('Buoy',(x,.19,z),(.32,.55,.32),red)
    cyl('Buoy stripe',(x,.3,z),(.326,.105,.326),ivory)
    cyl('Buoy top',(x,.55,z),(.08,.23,.08),navy)
for i in range(115):
    x,z=u(-13,14),u(4,12)
    if (x/7)**2+(z/5)**2<1:continue
    box('Glint',(x,u(.018,.044),z),(u(.18,.99),.006,u(.025,.083)),choose(['51a8a7','97d8cd','308f96']),(0,u(13,35),0))
# Far archipelago and sails.
for i in range(42):
    x=u(-63,37);z=u(-59,-35)
    if -11<x<5:continue
    shape('headland','Headland',(x,-1,z),(u(4,12),u(3,9.2),u(5,11)),choose(['8daec5','9abec4','a6bdd6']),(0,u(0,360),0))
def boat(x,z,k):
    box('Hull',(x,.23*k,z),(2.62*k,.43*k,.9*k),navy,(0,-8,0))
    box('Gunwale',(x,.44*k,z),(2.73*k,.12*k,.96*k),ivory,(0,-8,0))
    cyl('Mast',(x,1.92*k,z),(.07*k,3.38*k,.07*k),wood)
    for i in range(24):
        w=(24-i)*.044*k
        box('Sail',(x+w*.51, (.66+i*.119)*k,z),(w,.122*k,.065*k),ivory)
    box('Pennant',(x-.36*k,3.47*k,z),(.72*k,.245*k,.05*k),red)
boat(-13,-1,.91)
boat(6,-12,.76)
# Three distant gull silhouettes.
for x,y,z,k in [(4.1,8.6,-6,.53),(5.8,9.28,-7,.4),(-10,7.8,-3,.35)]:
    for side in (-1,1):
        box('Gull wing',(x+side*k*.45,y+k*.13,z),(k,.085*k,.28*k),navy,(0,0,side*19))
        box('Gull tip',(x+side*k*1.19,y+k*.16,z),(k*.62,.055*k,.17*k),navy,(0,0,-side*24))
(root/'scenes').mkdir(exist_ok=True)
(root/'game.json').write_text(json.dumps(dict(version=1,name='Beacon Reach',dimension='3d',start_scene='scenes/main.scene.json',targets=['windows'],engine='0.1.33',actions={}),indent=2))
(root/'scenes/main.scene.json').write_text(json.dumps(dict(version=1,entities=entities),separators=(',',':')))
print(len(entities),'entities')
