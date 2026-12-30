"""The ten basic props of the starter pack (UI fixes U62.1), as settings of the
building maker: python tools/library/props/basics.py <folder>

Each follows photos of the real thing. The files are made into models with
`cargo run -p bhippi-building --example buildings -- --out <folder> --most 2048`
(crate `bhippi-building`, branch feat/vehicles) and copied to
crates/bhippi-game/library/; `record_the_built_in_pack` then measures them and
draws their pictures. Closed nets run their rows the way that leaves the faces
outside: turned round, the baked shadow is black."""
import json,math,random,sys,os
out=sys.argv[1]; os.makedirs(out,exist_ok=True)
R=lambda v:[R(x) for x in v] if isinstance(v,(list,tuple)) else (round(v,5) if isinstance(v,float) else v)
def fix(o):
    if isinstance(o,dict): return {k:fix(v) for k,v in o.items()}
    return [fix(x) for x in o] if isinstance(o,(list,tuple)) else (round(o,5) if isinstance(o,float) else o)
def box(at,size,m,r=.003,rot=None,**k):
    d=dict(t='box',at=at,size=size,m=m,r=r,**k)
    if rot: d['rot']=rot
    return d
def lathe(p,m,n=32,at=(0,0,0),rot=(0,0,90)): return dict(t='lathe',at=list(at),rot=list(rot),p=p,m=m,n=n)
def grp(parts,**k): return dict(t='group',parts=parts,**k)
def bar(p,w,h,m,r=.002,up=(0,1,0),lin=False): return dict(t='bar',p=p,w=w,h=h,m=m,r=r,up=list(up),lin=lin)
def tube(p,r,m,n=10,lin=False): return dict(t='tube',p=p,r=r,m=m,n=n,lin=lin)
def net(rows,m,thick=0): return dict(t='sheet',row=len(rows[0]),p=[q for r in rows for q in r],thick=thick,m=m)
def write(id,name,kind,cat,about,mats,parts,wear,nodes=(),views=()):
    d=dict(format='bhippi-building',version=1,name=name,kind=kind,category=cat,order=50000,about=about,mats=mats,wear=wear,parts=parts)
    if nodes: d['nodes']=list(nodes)
    s=json.dumps(fix(d)); open(f'{out}/{id}.building.json','w',newline='\n').write(s+'\n'); print(id,len(s)//1024,'KB')

def dots(at_list,parts): return dict(t='many',parts=parts,at=at_list)
def arc(th,r,y): return [r*math.sin(th),y,r*math.cos(th)]
def disc(m,r,h,n=7): return lathe([[0,r],[h*.7,r*.75],[h,r*.05]],m,n,rot=(0,-90,0))
# --- Wooden barrel (photos: new oak barriques; galvanised hoops in pairs at the ends) ---
random.seed(4)
H,ro,rb=.90,.255,.306
rad=lambda y:ro+(rb-ro)*(1-((y-H/2)/(H/2))**2)
P=[]; N=26; ws=[random.uniform(.8,1.2) for _ in range(N)]; tot=sum(ws); a=0
ys=[0,.045,.14,.25,.36,.45,.54,.65,.76,.855,H]
for i in range(N):
    da=2*math.pi*ws[i]/tot; col=[]
    for u,dr in((0,-.0022),(.045,0),(.5,.0006),(.955,0),(1,-.0022)):
        col.append([arc(a+da*u,rad(y)+dr,y) for y in ys])
    P.append(net(col[::-1],'stave%d'%random.randrange(3))); a+=da
for e in(0,1):
    y=lambda v:v if not e else H-v
    q=[[y(0),ro-.0022],[y(-.0005),ro-.010],[y(.010),ro-.020],[y(.034),ro-.024],[y(.036),ro-.026]]
    P.append(lathe(q[::-1] if not e else q,'chime',52))
def hoop(y,w,ang):
    a,b=y-w/2,y+w/2; t=.0022
    q=[lathe([[a,rad(a)-.001],[a,rad(a)+t],[y,rad(y)+t+.0003],[b,rad(b)+t],[b,rad(b)-.001]],'hoop',52)]
    for s in(-.32,.32): q.append(grp([disc('hoop',.0052,.0032)],at=arc(ang+s*.055,rad(y+s*w*.7)+t,y+s*w*.7),rot=[0,math.degrees(ang+s*.055),0]))
    return q
for y,w in((.0245,.045),(.093,.036),(.262,.036)):
    for yy in(y,H-y): P+=hoop(yy,w,.55+random.uniform(-.05,.05))
for y0 in(H-.034,.034):
    rr=ro-.021; w=2*rr/6; z=lambda x:math.sqrt(max(rr*rr-x*x,0))
    for k in range(6):
        x0=-rr+k*w+.0003; x1=x0+w-.0006; rows=[]
        xs=[x0+(x1-x0)*i/4 for i in range(5)]
        up=1 if y0>.4 else -1
        g=[[ [x,y0+up*.0,-max(z(x),.004)+2*max(z(x),.004)*v/4] for v in range(5)] for x in xs]
        for q in(0,4):
            for p_ in g[q]: p_[1]-=up*.0012
        P.append(net(g if up>0 else g[::-1],'stave%d'%(k%3)))
P.append(grp([disc('cork',.019,.012,16)],at=arc(2.2,rad(H/2)-.002,H/2),rot=[0,math.degrees(2.2),0]))
write('barrel','Wooden barrel','Barrel','props/containers','A new oak barrique: twenty-six staves of uneven width, six riveted galvanised hoops, heads set in their groove, a bung.',
 dict(stave0='beam #cfa878/0.62',stave1='beam #c69c69/0.64',stave2='beam #d8b487/0.6',chime='#c39a68/0.7',hoop='#a7abad/0.4/0.9',cork='#d9d2c4/0.6'),P,
 dict(level=.7,film=.2,grime=.8,streaks=.45,rust=.25,chips=0,fade=.2,scuffs=.4,soot=0,dirt='#6b5236',primer='#7a5230'))

# --- Oil drum (photo: 200 l drum, smooth sides, two double-rolled hoops) ---
r=.2885; H=.88
def roll(y): return [[y-.024,r],[y-.019,r+.002],[y-.013,r+.0085],[y-.008,r+.0105],[y-.003,r+.0088],[y,r+.0078],[y+.003,r+.0088],[y+.008,r+.0105],[y+.013,r+.0085],[y+.019,r+.002],[y+.024,r]]
low=[[.014,.0005],[.014,.262],[.010,.276],[.010,.2835],[-.001,.2855],[-.003,.290],[.002,.2945],[.012,.2945],[.017,.291],[.021,r]]
top=[[a,b] for a,b in low]
p=low+[[.16,r]]+roll(.305)+[[.44,r]]+roll(.585)+[[.73,r]]+[[H-a,b] for a,b in top[::-1]]
P=[lathe(p,'drum',56)]
P.append(tube([[r+.0002,.03,0],[r+.0002,.275,0]],.0012,'drum',5,True)); P.append(tube([[r+.0002,.335,0],[r+.0002,.555,0]],.0012,'drum',5,True)); P.append(tube([[r+.0002,.615,0],[r+.0002,.85,0]],.0012,'drum',5,True))
yt=H-.014
for x,q in((.200,.034),(-.212,.0195)):
    P.append(lathe([[0,q*1.42],[.0035,q*1.38],[.0045,q*1.15],[.0095,q*1.10],[.0115,q*1.0],[.0115,q*.78],[.0045,q*.74],[.0045,.0005]],'zinc',24,at=(x,yt,0)))
    P.append(box([x,yt+.0068,0],[q*1.44,.0045,q*.20],'zinc',.0010))
write('oil-drum','Oil drum','Drum','props/containers','A 200 litre steel drum: rolled chimes, two double rolling hoops, a welded seam, a two inch and a three quarter inch bung.',
 dict(drum='#b3261b/0.3',zinc='#b4b8ba/0.38/0.9'),P,dict(level=.8,film=.25,grime=.7,streaks=.5,rust=.3,chips=.35,fade=.25,scuffs=.6,soot=0,dirt='#5e554a',primer='#6b4a3a'))

# --- Shipping crate (photo: an old book crate: wide boards, end battens, stencils) ---
random.seed(9); S=.8; h=S/2; P=[]; bt=.020
wood=lambda:'pine%d'%random.randrange(3)
nails=[]
def boards(n,L,W,z,rev=0):
    q=[]; ws=[random.uniform(.85,1.15) for _ in range(n)]; t=sum(ws); y=-W/2
    for w in ws:
        w=w/t*W; q.append(box([0,y+w/2,z-.009+random.uniform(-.0004,.0004)],[L,w-.0016,.018],wood(),.0012)); y+=w
    return q
nail=lambda x,y,z:grp([disc('nail',.0042,.0013,6)],at=[x,y,z])
# front and back carry the lettering, with a batten at each end
W=S-.09
for f in range(2):
    q=boards(4,S-.004,W,h-bt)
    for s in(-1,1):
        q.append(box([s*(h-.048),0,h-bt/2],[.082,W-.004,bt],wood(),.0022))
        for y in(-.30,-.21,-.12,-.04,.05,.13,.22,.30): q.append(nail(s*(h-.048)+random.uniform(-.018,.018),y+random.uniform(-.012,.012),h))
    if f==0:
        k=dict(t='text',flat=True,m='ink',wide=.72)
        q+=[dict(k,text='FRAGILE',at3=[0,.165,h-bt+.0004],h=.098,w=.21),dict(k,text='HANDLE WITH CARE',at3=[0,.055,h-bt+.0004],h=.036,w=.17),dict(k,text='KEEP DRY',at3=[0,-.035,h-bt+.0004],h=.056,w=.20),dict(k,text='No 47   GROSS 62 KG',at3=[0,-.115,h-bt+.0004],h=.026,w=.16)]
    else:
        k=dict(t='text',flat=True,m='ink',wide=.72)
        q+=[dict(k,text='THIS SIDE UP',at3=[0,.03,h-bt+.0004],h=.060,w=.20)]
        for s in(-1,1): q+=[dict(t='slab',v='f',p=[[s*.17-.011,-.20],[s*.17+.011,-.20],[s*.17+.011,-.10],[s*.17-.011,-.10]],at=h-bt-.0004,thick=.0022,r=.0003,q=.1,m='ink'),dict(t='slab',v='f',p=[[s*.17-.034,-.10],[s*.17+.034,-.10],[s*.17+.002,-.05],[s*.17-.002,-.05]],at=h-bt-.0004,thick=.0022,r=.0003,q=.1,m='ink')]
    P.append(grp(q,at=[0,h+.01,0],rot=[0,180*f,0]))
for f in range(2):
    q=boards(4,S-2*bt-.006,W,h-bt-.0002)
    P.append(grp(q,at=[0,h+.01,0],rot=[0,90+180*f,0]))
# lid and bottom, two battens across each
for up in(1,-1):
    q=[]; n=5; ws=[random.uniform(.85,1.15) for _ in range(n)]; t=sum(ws); z=-S/2
    for w in ws:
        w=w/t*S; q.append(box([0,0,z+w/2],[S,.020,w-.002],wood(),.0014)); z+=w
    y=h+.01+up*(W/2+.0105)
    if up>0:
        for x in(-.27,.27):
            q.append(box([x,.0205,0],[.075,.021,S-.03],wood(),.0025))
            for z in(-.35,-.29,-.17,-.10,.02,.09,.17,.24,.31,.36): q.append(grp([disc('nail',.0042,.0013,6)],at=[x+random.uniform(-.02,.02),.031,z],rot=[-90,0,0]))
        for z in(-.375,.375):
            for x in(-.37,-.15,0,.15,.37): q.append(grp([disc('nail',.0042,.0013,6)],at=[x,.010,z],rot=[-90,0,0]))
    else:
        for x in(-.29,.29): q.append(box([x,-.022,0],[.09,.026,S],wood(),.003))
    P.append(grp(q,at=[0,y,0]))
write('crate','Wooden crate','Crate','props/containers','An old nailed pine crate: wide boards, battens at its ends and on its lid, skids below, stencilled in black.',
 dict(pine0='beam #cf9c5c/0.66',pine1='beam #bd8748/0.7',pine2='beam #d8ab6e/0.64',nail='#4c4742/0.6/0.8',ink='#1d1a17/0.8'),P,
 dict(level=1,film=.25,grime=1,streaks=.35,rust=.4,chips=0,fade=.25,scuffs=.6,soot=0,dirt='#5a3f22'))

# --- Anvil (photo: London pattern anvil on its block) ---
P=[]
def rrect(cx,hx,hz,c,n=4):
    # a rounded rectangle, points round it, the first in the middle of a long side
    c=min(c,hx*.98,hz*.98); o=[]
    for sx,sz,a0 in((1,1,90),(1,-1,0),(-1,-1,-90),(-1,1,180)):
        for i in range(n+1):
            t=math.radians(a0-90*i/n); o.append([cx+sx*(hx-c)+c*math.cos(t),sz*(hz-c)+c*math.sin(t)])
    m=[cx,hz]; pts=[m]
    def seg(a,b,k): return [[a[0]+(b[0]-a[0])*i/k,a[1]+(b[1]-a[1])*i/k] for i in range(1,k)]
    q=[]; L=len(o)
    for i in range(L):
        q.append(o[i]); nx=o[(i+1)%L]
        if (i+1)%(n+1)==0: q+=seg(o[i],nx,7 if (i//(n+1))%2==1 else 4)
    return q+[q[0]]
# height, left end, right end, half depth, corner
sec=[(0,-.150,.142,.090,.012),(.012,-.152,.144,.091,.014),(.030,-.148,.140,.086,.018),(.048,-.126,.119,.070,.022),(.070,-.103,.098,.055,.024),(.096,-.090,.086,.047,.022),(.120,-.090,.086,.045,.020),(.146,-.104,.096,.046,.016),(.170,-.132,.114,.049,.012),(.192,-.172,.130,.0525,.008),(.212,-.218,.142,.0550,.006),(.228,-.258,.148,.0555,.005),(.242,-.272,.150,.0560,.004)]
def dense(p,n):
    o=[]
    for i in range(len(p)-1):
        q=[p[max(i-1,0)],p[i],p[i+1],p[min(i+2,len(p)-1)]]
        for j in range(n):
            t=j/n; o.append([.5*(2*b+(c-a)*t+(2*a-5*b+4*c-d_)*t*t+(3*b-a-3*c+d_)*t**3) for a,b,c,d_ in zip(*q)])
    return o+[list(p[-1])]
rows=[]; sec=dense(sec,3)
for k,(y,l,r_,d,c) in enumerate(sec):
    f=max(0,1-y/.05); ring=[]
    for x,z in rrect((l+r_)/2,(r_-l)/2,d,c):
        u=(x+.004)/.088; v=z/.058
        lift=f*(.034*max(0,1-u*u)**.6+.012*max(0,1-v*v)**.6)
        ring.append([x,y+lift,z])
    rows.append(ring)
P.append(net(rows,'iron'))
# face: a steel plate, crisp, its edges rubbed bright
P.append(box([-.061,.2495,0],[.424,.015,.1125],'face',.0024))
P.append(box([-.061,.24975,0],[.4243,.0135,.1128],'rub',.0034))
# hardy and pritchel hole
P.append(box([-.212,.2571,.0],[.0260,.0006,.0260],'rub',.0002)); P.append(box([-.212,.2573,.0],[.0228,.0006,.0228],'hole',.0002))
P.append(lathe([[0,.0085],[.0004,.0082],[.0005,.0005]],'hole',14,at=(-.248,.2570,-.026)))
# the table, a step lower, and the horn
P.append(dict(t='loft',along='x',smooth=1,n=2,m='iron',s=[[.140,.2085,0,.105,.066,.005],[.170,.2100,0,.104,.063,.005],[.191,.2090,0,.102,.065,.005]]))
hs=[]; K=14
for k in range(K+1):
    u=(k/K)**1.05; hw=.0470*(1-u**1.7)**.66+.0038; hh=.0288*(1-u**1.45)**.74+.0040
    top=.2415+.012*math.sin(min(1,u*1.1)*math.pi/2); cy=top-hh; x=.189+.186*u; ring=[]
    sq=max(0,1-u/.30)**1.3; e=1-.62*sq
    for i in range(25):
        a=2*math.pi*i/24; ca,sa=math.cos(a),math.sin(a)
        ring.append([x,cy+hh*math.copysign(abs(ca)**e,ca),hw*math.copysign(abs(sa)**e,sa)])
    hs.append(ring)
t_=hs[-1]; cy=sum(p[1] for p in t_[:-1])/24
hs.append([[.3775,cy+(p[1]-cy)*.55,p[2]*.55] for p in t_]); hs.append([[.3785,cy+(p[1]-cy)*.04,p[2]*.04] for p in t_])
P.append(net(hs,'horn'))
write('anvil','Anvil','Anvil','props/tools','A smith\'s anvil of the London pattern: long heel, stepped table, horn, hardened face with hardy and pritchel hole, waist and arched foot.',
 dict(iron='#5f564e/0.58/0.7',face='#b4aba2/0.40/0.95',rub='#cdc6bd/0.3/1',horn='#8f8780/0.42/0.9',hole='#0b0a09/0.95'),P,
 dict(level=1,film=.3,grime=1,streaks=.2,rust=.35,chips=0,fade=0,scuffs=1,soot=.25,dirt='#3f2f22'))

# --- Pillar (photos: the temple of Hephaestus: no base, sharp arrises, cushion capital) ---
random.seed(31); P=[]; F=20
P.append(box([0,.075,0],[.80,.15,.80],'stone',.007))
y0,y1=.15,2.50; r0,r1=.335,.262
prof=lambda u:r0+(r1-r0)*u+.006*math.sin(math.pi*u)
joints=[0,.27,.53,.78,1]; KF=6
for d in range(4):
    a=y0+(y1-y0)*joints[d]; b_=y0+(y1-y0)*joints[d+1]; R_=7; sh=random.uniform(-.0018,.0018)
    ylist=[a+.0008,a+.006]+[a+(b_-a)*i/(R_-1) for i in range(1,R_-1)]+[b_-.006,b_-.0008]
    hit=[[0]*(len(ylist)) for _ in range(F+1)]
    for k in range(F):
        for i in range(len(ylist)):
            if random.random()<(.30 if i in(0,1,len(ylist)-2,len(ylist)-1) else .10): hit[k][i]=random.uniform(.004,.013)
    hit[F]=hit[0]
    for k in range(F):
        rows=[]
        for i,y in enumerate(ylist):
            u=(y-y0)/(y1-y0); r=prof(u)+sh; e=.0035 if i in(0,len(ylist)-1) else 0
            fade=1 if d<3 or y<b_-.05 else max(0,(b_-y)/.05)**.5
            dep=.043*r/r0*fade; row=[]
            for q in range(KF+1):
                v=q/KF; c=hit[k][i]*max(0,1-v*5)+hit[k+1][i]*max(0,1-(1-v)*5)
                row.append(arc(2*math.pi*(k+v)/F,r-e-max(dep*math.sin(math.pi*v)**.9,c),y))
            rows.append(row)
        P.append(net(rows,'shaft'))
P.append(lathe([[2.50,.255],[2.502,.2630],[2.512,.2640],[2.514,.2585],[2.518,.2585],[2.520,.2655],[2.530,.2665],[2.532,.261],[2.536,.261],[2.538,.269],[2.552,.279],[2.580,.305],[2.612,.335],[2.640,.357],[2.660,.366],[2.676,.366],[2.690,.356],[2.692,.340]],'stone',60))
P.append(box([0,2.785,0],[.78,.19,.78],'stone',.006))
write('pillar','Stone pillar','Column','props/architecture','A Doric column: twenty flutes with sharp, here and there broken arrises, four drums, a cushion capital under a square abacus.',
 dict(stone='plaster #dcc9ab/0.8',shaft='plaster #e2d1b5/0.78'),P,dict(level=1,film=.3,grime=1,streaks=.9,rust=0,chips=0,fade=.3,scuffs=0,soot=.12,dirt='#8a6a48'))

# --- Well: coursed stones, coping, posts, roof, windlass, rope, bucket ---
random.seed(12); P=[]; Ro,Ri=.70,.50; y=0
for c in range(5):
    ch=.142+random.uniform(-.012,.012); n=13+random.randrange(3); a=random.random(); cuts=sorted((k+random.uniform(-.18,.18))/n for k in range(n))
    for k in range(n):
        a0=cuts[k]; a1=cuts[(k+1)%n]+(1 if k==n-1 else 0); mid=(a0+a1)/2*2*math.pi+a; wid=(a1-a0)*2*math.pi
        j=random.uniform(-.014,.014); g=.011; rows=[]
        L=dict(t='loft',along='z',smooth=2,n=3,m='rock%d'%random.randrange(3))
        wO=2*(Ro+j)*math.sin(wid/2)-g; wI=2*Ri*math.sin(wid/2)-g; hh=ch-g
        L['s']=[[0,0,Ri*math.cos(wid/2),wI,hh,.014],[0,0,Ro*math.cos(wid/2)-.025+j,wO,hh,.018],[0,random.uniform(-.004,.004),Ro+j-.004,wO*.90,hh*.86,.026],[0,0,Ro+j+.004,wO*.6,hh*.5,.02]]
        P.append(grp([L],at=[0,y+ch/2,0],rot=[0,math.degrees(mid),0]))
    y+=ch
P.append(lathe([[0,Ri+.02],[0,Ro-.028],[y,Ro-.028],[y,Ri+.02],[0,Ri+.02]],'mortar',48))
n=11
for k in range(n):
    wid=2*math.pi/n; j=random.uniform(-.008,.008); rows=[]; st=6; g=.006/Ro
    pts=[[ (Ro+.06+j)*math.sin(-wid/2+g+(wid-2*g)*i/st),(Ro+.06+j)*math.cos(-wid/2+g+(wid-2*g)*i/st)] for i in range(st+1)]+[[(Ri-.02)*math.sin(wid/2-g-(wid-2*g)*i/st),(Ri-.02)*math.cos(wid/2-g-(wid-2*g)*i/st)] for i in range(st+1)]
    P.append(grp([dict(t='slab',v='t',p=pts,at=0,thick=.085+j*.4,r=.012,q=.045,c=[0,st,st+1,2*st+1],m='rock%d'%(k%3))],at=[0,y+.044,0],rot=[random.uniform(-.5,.5),360*k/n,random.uniform(-.4,.4)]))
top=y+.088
P.append(lathe([[0,.0005],[0,Ri+.02]],'water',40,at=(0,.12,0)))
for s in(-1,1):
    P.append(box([s*.60,top+.60,0],[.10,1.24,.10],'post',.008)); P.append(box([s*.60,top+.012,0],[.17,.05,.17],'post',.006))
    P.append(box([s*.60,top+1.20,0],[.085,.085,1.22],'post',.006))
    for q in(-1,1):
        P.append(bar([[s*.60,top+1.20,q*.60],[s*.60,top+1.72,0]],.07,.07,'post',.005,up=(1,0,0),lin=True))
        P.append(bar([[s*.60,top+.86,q*.03],[s*.60,top+1.17,q*.34]],.05,.05,'post',.004,up=(1,0,0),lin=True))
P.append(box([0,top+1.715,0],[1.56,.09,.05],'post',.006))
sl=math.atan2(.52,.60); L=math.hypot(.52,.68)+.03
for q in(-1,1):
    row=[]; nr=8; ex=(L+.02)/nr
    for i in range(nr):
        x=-.77
        while x<.765:
            w=min(random.uniform(.085,.15),.775-x)
            if .775-x-w<.05: w=.775-x
            row.append(box([x+w/2,.012+random.uniform(-.001,.002),ex*(i+.62)+random.uniform(-.006,.006)],[w-.004,.011,ex*1.55],'shake%d'%random.randrange(3),0,rot=[math.degrees(-.0),0,0])); row[-1]['rot']=[-4.5,0,0]; x+=w
    under=[box([0,-.012,ex*(i+.5)],[1.50,.016,.07],'post',.002) for i in range(nr)]
    P.append(grp(row+under,at=[0,top+1.765,0],rot=[math.degrees(sl),0 if q>0 else 180,0]))
ax=top+.62
drum=[lathe([[-.70,.0005],[-.70,.018],[-.47,.018],[-.468,.065],[.468,.065],[.47,.018],[.70,.018],[.70,.0005]],'post',20,rot=(0,0,0))]
for s in(-1,1): drum.append(lathe([[-.012,.068],[-.012,.071],[.012,.071],[.012,.068]],'ironw',24,at=(s*.43,0,0),rot=(0,0,0)))
turn=11; pt=[]
for i in range(turn*12+1): a=i/12*2*math.pi; pt.append([-.16+.022*a/2/math.pi*1.1,.0755*math.cos(a),.0755*math.sin(a)])
drum.append(tube(pt,.0105,'rope',7,True))
drum+=[tube([[.70,0,0],[.76,0,0],[.775,-.015,0],[.775,-.20,0],[.79,-.215,0],[.93,-.215,0]],.012,'ironw',10),lathe([[0,.0005],[0,.018],[.02,.021],[.06,.019],[.10,.021],[.115,.018],[.118,.0005]],'post',14,at=(.805,-.215,0),rot=(0,0,0))]
bk=[]; bh=.24; n=14
for k in range(n):
    g=.0010; rr=lambda v:.092+.03*v
    rows=[[[rr(v)*math.sin(2*math.pi*(k+u*.97+.015)/n),v*bh,rr(v)*math.cos(2*math.pi*(k+u*.97+.015)/n)] for u in(0,.5,1)] for v in(0,.3,.7,1)]
    bk.append(net(rows,'shake%d'%(k%3),.012))
bk.append(lathe([[0,.0005],[0,.084],[.012,.084],[.012,.0005]],'post',20,at=(0,.012,0)))
for v in(.16,.80): bk.append(lathe([[v*bh-.012,.092+.03*(v-.05)-.001],[v*bh-.012,.0945+.03*(v-.05)],[v*bh+.012,.0945+.03*(v+.05)],[v*bh+.012,.092+.03*(v+.05)-.001]],'ironw',28))
bk.append(tube([[.121,bh-.03,0],[.125,bh+.02,0],[.10,bh+.10,0],[.05,bh+.15,0],[0,bh+.165,0],[-.05,bh+.15,0],[-.10,bh+.10,0],[-.125,bh+.02,0],[-.121,bh-.03,0]],.005,'ironw',8))
by=top-.12
P.append(grp(bk,at=[.09,by,.076])); P.append(tube([[.09,by+bh+.165,.076],[.09,ax,.0755]],.0105,'rope',8,True))
write('well','Stone well','Well','props/architecture','A village well: five courses of rubble with a coping, a shingled roof on oak posts, a windlass with rope and bucket.',
 dict(rock0='stucco #a59c8a/0.92',rock1='stucco #8c8677/0.93',rock2='stucco #b5a88f/0.92',mortar='earth #6e6656',water='#0c1a1c/0.04',post='beam #6b4c32/0.75',shake0='beam #7a6a58/0.85',shake1='beam #6a5a4a/0.86',shake2='beam #86745f/0.85',ironw='#3a3836/0.55/0.8',rope='#a58a5c/0.95'),P,
 dict(level=1.1,film=.4,grime=1,streaks=.9,rust=.8,chips=.2,fade=.5,scuffs=.4,soot=.1,dirt='#55503f'),
 nodes=[dict(n='windlass',local=True,at=[0,ax,0],parts=drum,move=dict(kind='turn',axis=[1,0,0],range=[-180,180],name='Windlass'))])

# --- Vase (photos: Attic black-figure neck-amphora, about 500 BC) ---
random.seed(3); P=[]; sc=.4/253
def smooth(p,n=4):
    o=[]
    for i in range(len(p)-1):
        q=[p[max(i-1,0)],p[i],p[i+1],p[min(i+2,len(p)-1)]]
        for j in range(n):
            t=j/n; o.append([.5*(2*q[1][c]+(q[2][c]-q[0][c])*t+(2*q[0][c]-5*q[1][c]+4*q[2][c]-q[3][c])*t*t+(3*q[1][c]-q[0][c]-3*q[2][c]+q[3][c])*t**3) for c in(0,1)])
    return o+[p[-1]]
px=lambda p:[[a*sc,b*sc] for a,b in p]
bodyp=smooth(px([[33,19],[37,22],[50,31.5],[66,42],[86,55],[107,66.5],[128,75.5],[150,80.5],[166,79],[180,70],[190,57],[197,44],[202,36]]),3)
def rat(y):
    for a,b in zip(bodyp,bodyp[1:]):
        if a[0]<=y<=b[0]: return a[1]+(b[1]-a[1])*(y-a[0])/(b[0]-a[0])
    return bodyp[-1][1] if y>bodyp[-1][0] else bodyp[0][1]
def band(y0,y1,m,lift=0,n=60):
    ys=[y0]+[a for a,_ in bodyp if y0+1e-4<a<y1-1e-4]+[y1]
    P.append(lathe([[y,rat(y)+lift] for y in ys],m,n))
Y=lambda v:v*sc
P.append(lathe(px([[0,20],[-.2,37],[1,39.5],[5,41],[11,40.5],[16,37],[20,30],[24,22],[28,18.5]]),'black',56))
P.append(lathe(px([[28,18.5],[30,20.5],[32,20.5],[33,19]]),'clay',48))
band(Y(33),Y(51),'clay'); band(Y(51),Y(104),'black'); band(Y(104),Y(106.5),'clay'); band(Y(106.5),Y(108),'black'); band(Y(108),Y(166),'clay'); band(Y(166),Y(167.5),'black'); band(Y(167.5),Y(202),'clay')
P.append(lathe(smooth(px([[202,36],[204,34.5],[212,31.5],[222,31],[231,33],[235,37]]),2),'clay',52))
P.append(lathe(px([[235,37],[236,43],[238,48],[243,50.5],[250,50.5],[253,49],[253,43],[249,38],[240,31],[225,27],[200,30],[170,60],[120,58],[60,22],[45,.3]]),'black',56))
# painted figures: petals and strokes laid on the skin
lift=.00022
def surf(th,y,neck=False): return arc(th,(rat(y) if not neck else (31.2+max(0,(y/sc-222))*.35)*sc)+lift,y)
def petal(th,y,L,w,ang,m='black',n=4,neck=False,blunt=.5):
    ca,sa=math.cos(ang),math.sin(ang); rows=[]
    for i in range(n+1):
        u=i/n; ww=w*(math.sin(math.pi*min(1,u*(1-blunt*.5)+blunt*.25)) if blunt else (1-u)); ww=max(ww,.00005); r=[]
        for v in(-1,0,1):
            a_=v*ww; l=u*L; dx=l*sa+a_*ca; dy=l*ca-a_*sa; yy=y+dy; rr=rat(yy) if not neck else 31*sc
            r.append(surf(th+dx/rr,yy,neck))
        rows.append(r)
    P.append(net(rows,m))
n=44
for i in range(n): petal(2*math.pi*i/n,Y(171.5),Y(15),Y(1.75),0,blunt=.7,m='black' if i%2 else 'red')
band(Y(188.5),Y(190),'black',lift)
n=40
for i in range(n): petal(2*math.pi*i/n,Y(35.5),Y(14.5),Y(2.0),0,blunt=0)
# meander under the frieze
n=26; st=2*math.pi/n; hb=Y(8.5); yb=Y(110); tk=Y(1.15)
def stroke(a0,ya,a1,yb_,):
    rr=rat((ya+yb_)/2)
    if abs(a1-a0)*rr>abs(yb_-ya): g=[[surf(a0+(a1-a0)*i/2,ya+(tk/2)*s) for i in range(3)] for s in(-1,1)]
    else: g=[[surf(a0+s*tk/2/rr,y) for s in(-1,1)] for y in(min(ya,yb_)-tk/2,max(ya,yb_)+tk/2)]
    P.append(net(g,'black'))
for i in range(n):
    a=i*st; L=lambda u:a+u*st; V=lambda v:yb+v*hb
    for q in((0,0,0,1),(0,1,.78,1),(.78,1,.78,.32),(.78,.32,.30,.32),(.30,.32,.30,.68),(.30,.68,.54,.68),(0,0,1,0)):
        stroke(L(q[0]),V(q[1]),L(q[2]),V(q[3]))
# the frieze: palmettes between tendrils
n=8
for i in range(n):
    a=2*math.pi*(i+.5)/n; yb_=Y(127); up=i%2==0; c=Y(129) if up else Y(157); s_=1 if up else -1
    for k in range(11):
        t=(k-5)/5; petal(a,c,Y(25-5.5*abs(t)**1.5),Y(1.9),(0 if up else math.pi)+t*1.75,blunt=.75,m='red' if k in(1,3,7,9) else 'black')
    petal(a,c-s_*Y(3),Y(6),Y(3.6),0 if up else math.pi,blunt=.9)
    b=a+math.pi/n
    pts=[]
    for j in range(13):
        u=j/12; pts.append((a+(2*math.pi/n)*u,Y(143)+ (1 if up else -1)*-Y(17.5)*math.cos(math.pi*u)))
    g=[[],[],[]]
    for j,(th,y) in enumerate(pts):
        for q,o in enumerate((-1,0,1)): g[q].append(surf(th,y+o*Y(.75)))
    P.append(net(g,'black'))
    for z in(-1,1): petal(b+z*.030,Y(143),Y(8),Y(1.5),z*math.pi/2+(0 if z>0 else 0),blunt=.6)
# lotus chain on the neck
n=12
for i in range(n):
    a=2*math.pi*i/n
    for t in(-.75,-.38,0,.38,.75): petal(a,Y(207.5),Y(15-3*abs(t)),Y(1.25),t,blunt=.7,neck=True,m='red' if t==0 else 'black')
    for t in(-1,1): petal(a+math.pi/n,Y(227),Y(8),Y(1.1),math.pi+t*.45,blunt=.7,neck=True)
for z in(-1,1): P.append(bar([[z*Y(31),Y(222),0],[z*Y(44),Y(229),0],[z*Y(58),Y(228),0],[z*Y(68),Y(219),0],[z*Y(71),Y(204),0],[z*Y(69.5),Y(188),0],[z*Y(68),Y(176),0]],Y(15),Y(9.5),'black',Y(4),up=(0,0,1)))
write('vase','Clay vase','Vase','props/decor','A neck-amphora in the Attic black-figure manner: rays, meander, palmettes and tongues in black and dark red on orange clay.',
 dict(clay='#d9853f/0.5',black='#15110f/0.24',red='#6b2118/0.4'),P,dict(level=.7,film=.2,grime=.7,streaks=.1,rust=0,chips=.35,fade=.1,scuffs=.4,soot=0,dirt='#6a4630',primer='#cf8a55'))

# --- Traffic cone ---
P=[]; co=lambda y:.128-(.128-.024)*((y-.04)/.65)
P.append(dict(t='slab',v='t',p=[[-.18,-.13,.02],[-.13,-.18,.02],[.13,-.18,.02],[.18,-.13,.02],[.18,.13,.02],[.13,.18,.02],[-.13,.18,.02],[-.18,.13,.02]],at=.019,thick=.026,r=.006,q=.03,m='rubber'))
P.append(grp([box([.12,.005,.12],[.05,.010,.05],'rubber',.003)],round=4))
P.append(lathe([[.030,.150],[.036,.149],[.041,.142],[.046,.131],[.058,co(.058)+.0005],[.255,co(.255)],[.258,co(.258)-.0018]],'orange',56))
P.append(lathe([[.258,co(.258)-.0018],[.260,co(.260)-.0008],[.405,co(.405)-.0008],[.407,co(.407)-.0018]],'refl',56))
P.append(lathe([[.407,co(.407)-.0018],[.410,co(.410)],[.485,co(.485)],[.488,co(.488)-.0018]],'orange',56))
P.append(lathe([[.488,co(.488)-.0018],[.490,co(.490)-.0008],[.575,co(.575)-.0008],[.577,co(.577)-.0018]],'refl',48))
P.append(lathe([[.577,co(.577)-.0018],[.580,co(.580)],[.655,co(.655)],[.664,.0345],[.672,.0345],[.690,.029],[.698,.0255],[.700,.0225],[.698,.0195],[.60,.028],[.50,.040]],'orange',48))
write('traffic-cone','Traffic cone','Cone','props/traffic','A road cone of soft plastic on a base of recycled rubber, two reflecting sleeves, a grip at its tip.',
 dict(rubber='#1b1b1c/0.85',orange='#e8450f/0.42',refl='#e9ebec/0.26'),P,dict(level=1,film=.4,grime=1,streaks=.5,rust=0,chips=.1,fade=.3,scuffs=1,soot=0,dirt='#4c4741'))

# --- Boulder (photos: granite erratics: blocky, cracked, with lichen) ---
random.seed(77)
pl=[((0,1,0),.60),((.12,-1,.05),.80),((1,.15,.2),.98),((-1,.28,-.1),1.0),((.1,.2,1),.80),((-.2,.1,-1),.82),((.75,.65,.1),.92),((-.6,.75,.25),.86),((.3,.6,.75),.84),((-.45,.2,.85),.98),((.7,.1,-.75),1.03),((-.1,.75,-.7),.83),((.8,-.3,.6),1.05),((-.8,-.2,-.6),1.12)]
pl=[(tuple(a/math.sqrt(sum(b*b for b in n)) for a in n),o) for n,o in pl]
ph=[(random.uniform(0,6),random.uniform(0,6),random.uniform(0,6)) for _ in range(9)]
def nz(x,y,z,f):
    v=0
    for i,(a,b_,c) in enumerate(ph): v+=math.sin(x*f*(1+.31*i)*math.cos(i*1.7)+y*f*(1+.23*i)*math.sin(i*2.3)+z*f*(1+.17*i)*math.cos(i*3.1+1)+a)/(1+.35*i)
    return v/4
def rockd(d,lift=0):
    acc=0; k=60
    for n_,o in pl:
        q=sum(a*b for a,b in zip(d,n_))
        if q>.05: acc+=math.exp(-k*o/q)
    e=-math.log(acc)/k
    e*=1+.014*nz(*d,2.6)+.012*nz(*d,6)+.007*nz(*d,13)
    for (n_,c_,w,dp) in((( .55,.25,.80),.16,.050,.085),((.90,-.25,.36),-.30,.045,.060)):
        q=abs(sum(a*b for a,b in zip(d,n_))-c_+.03*nz(*d,5)); e-=dp*max(0,1-q/w)**.7*min(1,max(0,d[1]+.55)*2)
    e+=lift
    y=d[1]*e*.74+.42; t=max(0,.12-y); w=1/(1+2.2*t+9*t*t)
    return [d[0]*e*.60*w,y if y>.06 else .06-.06*(1-math.exp((y-.06)/.06)),d[2]*e*.56*w]
# a cube blown up to a ball: quads all over, no poles
G=34; W=lambda t:math.tan(t*math.pi/4)
for f in range(6):
    rows=[]
    for i in range(G+1):
        row=[]
        for j in range(G+1):
            a,b=W(-1+2*i/G),W(-1+2*j/G)
            d=[(1,a,-b),(-1,a,b),(b,1,-a),(b,-1,a),(b,a,1),(-b,a,-1)][f]; l=math.sqrt(sum(c*c for c in d)); row.append(rockd([c/l for c in d]))
        rows.append(row)
    P=[] if f==0 else P
    P.append(net(rows,'rock'))
for _ in range(70):
    while 1:
        d=[random.gauss(0,1) for _ in range(3)]; l=math.sqrt(sum(c*c for c in d)); d=[c/l for c in d]
        if d[1]>-.15 and random.random()<.35+.65*max(d[1],0): break
    t=[d[1],-d[0],0]; l=math.sqrt(sum(c*c for c in t)) or 1; t=[c/l for c in t]; b=[d[1]*t[2]-d[2]*t[1],d[2]*t[0]-d[0]*t[2],d[0]*t[1]-d[1]*t[0]]
    sz=random.choice([.035,.05,.05,.07,.10,.14]); fq=[random.uniform(0,6) for _ in range(4)]; g=[]
    for i in range(5):
        row=[]
        for j in range(5):
            x,y=-1+i/2,-1+j/2; m_=max(abs(x),abs(y)); h_=math.hypot(x,y) or 1; x,y=x/h_*m_,y/h_*m_; a=math.atan2(y,x)
            rr=.7*sz*(1+.16*math.sin(3*a+fq[0])+.10*math.sin(5*a+fq[1])+.05*math.sin(8*a+fq[2])); v=[d[c]+(t[c]*x+b[c]*y)*rr for c in range(3)]; l=math.sqrt(sum(c*c for c in v))
            row.append(rockd([c/l for c in v],.0016 if m_<.99 else .0002))
        g.append(row)
    P.append(net(g[::-1],random.choice(['lichen','lichen','lichen2'])))
write('boulder','Boulder','Rock','props/nature','A granite boulder: split along its planes, rounded by ice and weather, cracked, with patches of lichen.',
 dict(rock='stucco #aba69c/0.94',lichen='stucco #cfd0c6/0.96',lichen2='stucco #b3ae8e/0.96'),P,dict(level=1,film=.3,grime=1,streaks=.8,rust=0,chips=0,fade=.2,scuffs=0,soot=.05,dirt='#4f4a3c'))

# --- Short sword (photos: Metropolitan Museum, European, about 1400) ---
P=[]; g=.178; T=.75; BW=.0262
wid=lambda u:BW*(1-.72*u-.0*u*u)*(1 if u<.93 else max(0,1-((u-.93)/.07)**1.5)**.62)
us=[0,.02,.12,.25,.38,.5,.62,.72,.80,.87,.93,.955,.975,.99,1]
for s in(1,-1):
    rows=[]
    for u in us:
        y=g+(T-g)*u; w=max(wid(u),.0003); th=.0033*(1-.45*u); f=.0017*max(0,min(1,(.74-u)/.12)); e=min(1,w/.008)
        xs=[(-1,.0002),(-.80,th*.52),(-.42,th*.98),(-.33,th),(-.25,th-f),(0,th-f*1.12),(.25,th-f),(.33,th),(.42,th*.98),(.80,th*.52),(1,.0002)]
        rows.append([[s*x*w,y,s*z*e] for x,z in xs])
    P.append(net(rows,'blade'))
# the cross: bent towards the point, fine ribs filed across it
gs=[]; K=22
for k in range(K+1):
    t=-1+2*k/K; x=.083*t; y=g-.004+.0265*abs(t)**1.9; hh=.0068*(1-.45*abs(t)); zz=.0050*(1-.40*abs(t)); 
    if k in(0,K): hh*=1.35; zz*=1.2
    sl=.0265*1.9*abs(t)**.9*(1 if t>0 else -1)/.083; l=math.hypot(1,sl); nx,ny=-sl/l,1/l
    gs.append([[x+nx*hh*math.cos(a),y+ny*hh*math.cos(a),zz*math.sin(a)] for a in [2*math.pi*i/12+.26 for i in range(13)]])
P.append(net(gs,'guard'))
for q in(gs[0],gs[-1]):
    c=[sum(p[i] for p in q[:-1])/12 for i in range(3)]; r2=[[c[i]+(p[i]-c[i])*.05 for i in range(3)] for p in q]; P.append(net([r2,q] if q is gs[0] else [q,r2],'guard'))
for k in range(-26,27):
    t=k/27.5; x=.083*t; y=g-.004+.0265*abs(t)**1.9; hh=.0068*(1-.45*abs(t)); zz=.0050*(1-.40*abs(t)); a=math.degrees(math.atan(.0265*1.9*abs(t)**.9*(1 if t>0 else -1)/.083))
    c_,s_=math.cos(math.radians(a)),math.sin(math.radians(a)); q=[]
    for o in(-.00035,.00035): q.append([[x+o*c_-s_*(hh+.00012)*math.cos(b),y+o*s_+c_*(hh+.00012)*math.cos(b),(zz+.00012)*math.sin(b)] for b in [2*math.pi*i/12+.26 for i in range(13)]])
    P.append(net(q,'dark'))
# grip: wider at the cross, leather over cord
rows=[]; y0,y1=.0485,.1725; R_=26
for i in range(R_*2+1):
    u=i/(R_*2); y=y0+(y1-y0)*u; b=.0007 if i%2 else 0; hx=.0088+.0042*u+b; hz=.0076+.0022*u+b
    rows.append([[hx*math.sin(a),y+.0009*math.sin(a),hz*math.cos(a)] for a in [2*math.pi*j/16 for j in range(17)]])
P.append(net(rows,'grip'))
# pommel: a disc with a raised rim, an inlaid field and the peened end of the tang
pr=.0225; py=.0265
for z in(1,-1):
    P.append(lathe([[0,pr],[.0045,pr],[.0062,pr-.0016],[.0066,pr-.0040],[.0062,pr-.0046],[.0062,pr-.0088],[.0068,pr-.0094],[.0074,pr-.0104],[.0077,pr-.0140],[.0078,.0004]],'pommel',36,at=(0,py,0),rot=(0,-90*z,0)))
    for i in range(20):
        a=2*math.pi*i/20
        if i%5!=4: P.append(grp([box([0,pr-.0067,.0063],[.0009,.0030,.0005],'dark',.0001),box([.0017,pr-.0067,.0063],[.0009,.0030 if i%2 else .0018,.0005],'dark',.0001)],at=[0,py,0],rot=[0,0 if z>0 else 180,math.degrees(a)]))
P.append(box([0,.0025,0],[.0085,.0050,.0070],'pommel',.0012))
P.append(box([0,.0465,0],[.0155,.0040,.0125],'pommel',.0012))
write('sword','Short sword','Sword','props/weapons','A sword of about 1400: broad blade tapering straight to its point, a wide fuller, a ribbed cross bent to the blade, a wrapped leather grip and an inlaid disc pommel.',
 dict(blade='#e4e2df/0.2/1',guard='#b7a98f/0.38/0.85',grip='#4a3526/0.62',pommel='#c3b79f/0.36/0.85',dark='#2a221a/0.7'),P,
 dict(level=.6,film=.1,grime=.5,streaks=0,rust=.08,chips=0,fade=0,scuffs=.5,soot=0,dirt='#4a3b2c'))
