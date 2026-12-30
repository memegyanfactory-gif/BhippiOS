// The shaders. Car paint and wear follow docs/vehicles/SHADING.md.
'use strict';
(() => {
  const BV = window.BV, S = (BV.S = {});

  // ---- shared pieces
  const NOISE = `
const float PI=3.14159265358979;
uvec3 pcg(uvec3 v){v=v*1664525u+1013904223u;v.x+=v.y*v.z;v.y+=v.z*v.x;v.z+=v.x*v.y;v^=v>>16u;v.x+=v.y*v.z;v.y+=v.z*v.x;v.z+=v.x*v.y;return v;}
vec3 rnd(ivec3 c){return vec3(pcg(uvec3(c+100000)))/4294967295.;}
float ign(vec2 p){return fract(52.9829189*fract(dot(p,vec2(.06711056,.00583715))));}
float vn(vec3 p){vec3 i=floor(p),f=p-i;f=f*f*(3.-2.*f);ivec3 c=ivec3(i);
 float a=mix(rnd(c).x,rnd(c+ivec3(1,0,0)).x,f.x),b=mix(rnd(c+ivec3(0,1,0)).x,rnd(c+ivec3(1,1,0)).x,f.x);
 float d=mix(rnd(c+ivec3(0,0,1)).x,rnd(c+ivec3(1,0,1)).x,f.x),e=mix(rnd(c+ivec3(0,1,1)).x,rnd(c+ivec3(1,1,1)).x,f.x);
 return mix(mix(a,b,f.y),mix(d,e,f.y),f.z);}
float fbm(vec3 p,int n){float s=0.,a=.5,w=0.;for(int i=0;i<n;i++){s+=a*vn(p);w+=a;a*=.5;p=p*2.03+vec3(17.3,9.1,4.7);}return s/w;}
vec2 vogel(int i,float n,float a){float r=sqrt((float(i)+.5)/n),t=float(i)*2.39996323+a;return r*vec2(cos(t),sin(t));}
`;

  // How a headlamp throws its light: wide and flat, cut off just under the
  // horizon. `w` a direction, `f` where the lamp looks.
  S.THROWN = `
uniform float uHigh;
float thrown(vec3 w,vec3 f){float z=dot(w,f);if(z<=.04)return 0.;vec3 x=normalize(cross(vec3(0,1,0),f)),y=cross(f,x);float a=dot(w,x)/z,b=dot(w,y)/z;
 return max(smoothstep(.006,-.020,b),uHigh)*(exp(-a*a*8.-b*b*55.)*(1.-.35*uHigh)+.38*exp(-a*a*2.2-b*b*18.))+uHigh*1.5*exp(-a*a*20.-b*b*260.);}
`;

  // What air and haze send from every side.
  const AIRY = `uniform vec3 uSunDir,uSunC,uSkyE,uHaze;uniform sampler2D tAir;uniform sampler3D tFoam;uniform vec4 uCloud,uVeil;uniform float uGrey;
float hg(float c,float g){return (1.-g*g)/(4.*PI*pow(max(1.+g*g-2.*g*c,1e-4),1.5));}
vec4 foam(vec3 p){return textureLod(tFoam,p,0.);}
vec3 clear(vec3 d){
 float e=asin(clamp(d.y,0.,1.)),c=dot(normalize(d.xz+1e-6),normalize(uSunDir.xz+1e-6)),s=dot(d,uSunDir);
 vec2 t=vec2((acos(clamp(c,-1.,1.))/PI*31.+.5)/32.,(sqrt(e/(.5*PI))*63.+.5)/128.);
 return textureLod(tAir,t,0.).rgb+textureLod(tAir,t+vec2(0,.5),0.).rgb*(.88*hg(s,.76)+.12*hg(s,.95));}
// A closed cover: brighter overhead, lumpy, and lighter where the sun stands.
vec3 grey(vec3 d){
 float y=max(d.y,0.);vec2 q=d.xz/(y+.20);
 float n=foam(vec3(q*.045,.2)).a*.50+foam(vec3(q*.13+.3,.6)).a*.30+foam(vec3(q*.42,.85)).a*.20;
 float l=(1.+2.*y)/3.*mix(.60,1.45,smoothstep(.32,.68,n));l=mix(.62,l,smoothstep(.0,.13,y));
 l*=mix(.62,1.22,.5+.5*dot(normalize(d+vec3(0,.25,0)),uSunDir));l+=.80*pow(max(dot(d,uSunDir),0.),7.);
 return mix(vec3(.86,.93,1.),vec3(1.,.985,.95),clamp(l-.35,0.,1.))*l*uGrey;}
vec3 bare(vec3 d){return uGrey>0.?grey(d):clear(d);}`;

  // The surroundings, made from sums. A studio is a room: its lamps stand on
  // the walls and the ceiling, in metres, so reflections move past them.
  const PLACE = `
uniform vec4 uRoomLo,uRoomHi;
uniform vec3 uFloorL;
vec3 roomHit(vec3 o,vec3 d){vec3 t=max((uRoomLo.xyz-o)/d,(uRoomHi.xyz-o)/d);return o+d*min(min(t.x,t.y),t.z);}
float rect(vec2 p,vec2 c,vec2 h,float s){vec2 d=abs(p-c)-h;return (1.-smoothstep(-s,s,d.x))*(1.-smoothstep(-s,s,d.y));}
// A light panel as studios have them: soft at the rim, a little dimmer towards it.
float panel(vec2 p,vec2 c,vec2 h,float s,float fall){vec2 q=clamp((p-c)/h,-1.2,1.2);return rect(p,c,h,s)*(1.-fall*q.x*q.x)*(1.-fall*q.y*q.y);}
#if ENV==0
// Dark studio: one very large light bank overhead that fades to one side, a
// soft wall of light where the camera stands, thin rims from the back, and
// walls that run out of the floor in a curve.
vec3 place(vec3 d){
 vec3 p=roomHit(vec3(0,1,0),d);vec3 c=vec3(0);
 if(p.y>uRoomHi.y-.01){
  float x=clamp((p.x+2.3)/5.2,0.,1.);vec2 off=max(abs(p.xz-vec2(.35,.35))-vec2(2.6,4.9),0.);
  c+=vec3(1.,.985,.962)*panel(p.xz,vec2(.35,.35),vec2(2.6,4.9),.18,.30)*(3.4+9.5*x*x);
  c+=vec3(.93,.965,1.)*panel(p.xz,vec2(0.,-8.3),vec2(3.4,.42),.09,.35)*7.5;
  // What the bank spills on the white ceiling round it.
  c+=vec3(1.,.985,.97)*.50*exp(-length(off)*.80)+vec3(.012);
 }else if(p.y<uRoomLo.y+.01)return uFloorL;
 else{
  float h=p.y;
  // The curve between floor and wall catches the light of the bank.
  c+=mix(uFloorL*.80,vec3(.0095,.0102,.0120),smoothstep(-.1,2.2,h));
  if(abs(p.x)>uRoomHi.x-.01){
   if(p.x>0.)c+=vec3(1.,.985,.965)*panel(vec2(p.z,h),vec2(.6,3.0),vec2(5.8,2.15),.26,.30)*3.9*smoothstep(.85,3.9,h);
   else c+=vec3(.94,.97,1.)*panel(vec2(p.z,h),vec2(-.4,3.15),vec2(5.6,.34),.08,.35)*5.5;
  }else if(p.z>0.)c+=vec3(1.,.985,.965)*panel(vec2(p.x,h),vec2(1.4,2.3),vec2(3.1,1.05),.18,.38)*3.0*smoothstep(.9,2.9,h);
  else c+=vec3(.93,.965,1.)*panel(vec2(abs(p.x),h),vec2(4.3,2.3),vec2(.42,1.5),.08,.35)*5.5;
 }
 return c;}
#elif ENV==1
// Light studio: a white cove without corners under one very large bank of
// light. The walls are bright at the foot and run into grey above, so a body
// side carries light, then dark, then the bank along its shoulder.
vec3 place(vec3 d){
 vec3 p=roomHit(vec3(0,1,0),d);
 if(p.y<uRoomLo.y+.01)return uFloorL;
 if(p.y>uRoomHi.y-.01){
  vec2 off=max(abs(p.xz-vec2(.1,.2))-vec2(2.3,5.3),0.);
  return vec3(1.,.992,.978)*panel(p.xz,vec2(.1,.2),vec2(2.3,5.3),.22,.20)*mix(2.9,5.8,smoothstep(-5.,5.4,p.z+p.x*.5))+vec3(.10,.102,.108)+vec3(.46)*exp(-length(off)*1.15);
 }
 float h=p.y;vec3 c=mix(uFloorL*.72,vec3(.215,.22,.235),smoothstep(-.3,3.0,h));
 if(abs(p.x)>uRoomHi.x-.01){
  if(p.x>0.)c+=vec3(1.,.992,.978)*panel(vec2(p.z,h),vec2(1.7,2.7),vec2(4.4,1.05),.24,.30)*1.5;
  else c+=vec3(.97,.985,1.)*panel(vec2(p.z,h),vec2(-.5,3.1),vec2(5.4,.40),.12,.30)*2.4;
 }else if(p.z<0.)c=mix(c,vec3(.10),rect(vec2(abs(p.x),h),vec2(3.3,1.9),vec2(.42,1.7),.10)*.80);
 else c+=vec3(1.,.992,.978)*panel(vec2(p.x,h),vec2(-1.2,2.5),vec2(2.6,.8),.22,.35)*1.1;
 return c;}
#elif ENV<4
// The open air. What air and haze send is worked out beforehand (tAir), clouds
// are cut out of a block of foam, hills stand far out. Trees and halls are
// drawn on top of it (S.landF, S.treeV).
${AIRY}// Drops in the air at a place: how much light a metre of it swallows.
float drops(vec3 p,bool fine){
 float h=(p.y-uCloud.y)/uCloud.z;if(h<=0.||h>=1.)return 0.;
 float at=foam(vec3(p.xz/23000.+vec2(.13,.41),.37)).a;vec4 a=foam(p/vec3(5200.,3600.,5200.)+vec3(.2,.1,.7));
 float cov=uCloud.x*smoothstep(.36,.60,at),k=smoothstep(0.,.10,h)*(1.-.80*smoothstep(.30,1.,h));
 float x=(a.r*.72+a.g*.28)*k-(1.-cov);if(x<=0.)return 0.;
 if(fine)x-=foam(p/820.+a.a*.15).b*.26*(1.-smoothstep(0.,.34,x));
 return clamp(x*6.,0.,1.)*uCloud.w;}
// Their light, and what still comes through.
vec4 clouds(vec3 d){
 if(uCloud.x<=0.||d.y<.014)return vec4(0,0,0,1);
 const float R=6.36e6;float b=R*d.y,h0=uCloud.y,h1=h0+uCloud.z,t0=sqrt(b*b+2.*R*h0+h0*h0)-b,t1=sqrt(b*b+2.*R*h1+h1*h1)-b;
 if(t0>80000.)return vec4(0,0,0,1);t1=min(t1,t0+16000.);
 const int N=46;float dt=(t1-t0)/float(N),t=t0+dt*rnd(ivec3(gl_FragCoord.xy,uFace+3)).x,T=1.,c=dot(d,uSunDir);vec3 L=vec3(0);
 float a0=mix(hg(c,-.12),hg(c,.82),.72),a1=mix(hg(c,-.08),hg(c,.42),.72),a2=mix(hg(c,-.04),hg(c,.18),.72);
 for(int i=0;i<N;i++){
  vec3 p=d*t;p.y=t*d.y+t*t*(1.-d.y*d.y)/(2.*R);float s=drops(p,true);
  if(s>0.){
   float q=0.,l=26.,w=0.;for(int j=0;j<6;j++){q+=drops(p+uSunDir*(w+l*.5),j<3)*l;w+=l;l*=2.;}
   float h=(p.y-h0)/uCloud.z;
   vec3 e=uSunC*(a0*exp(-q)+.62*a1*exp(-q*.36)+.50*a2*exp(-q*.09)+.022*exp(-q*.025))+mix(uSkyE*(.10+.16*h),vec3(dot(uSkyE,vec3(.3,.5,.2)))*(.10+.16*h),.45)+uFloorL*.22*(1.-h);
   float k=exp(-s*dt);L+=T*(1.-k)*e;T*=k;if(T<.015)break;}
  t+=dt;}
 float near=exp(-t0/(uHaze.z*26.));
 return vec4(mix(clear(d)*(1.-T),L,near),T);}
// How a hill or a wood on the horizon stands out against the air.
vec3 place(vec3 d){
 vec3 c;float s=dot(d,uSunDir);
 if(uGrey>0.)c=grey(d);
 else{c=clear(d);
  if(uVeil.x>0.){vec2 q=mat2(.82,.57,-.57,.82)*(d.xz/(max(d.y,0.)+.05));
   vec2 w=vec2(foam(vec3(q*.06,.1)).a,foam(vec3(q*.06+.4,.6)).a)-.5;
   float n=foam(vec3(q*vec2(.050,.15)+w*.34,.25)).a*.52+foam(vec3(q*vec2(.13,.40)+w*.6,.55)).a*.30+foam(vec3(q*vec2(.38,1.05)+w,.8)).r*.18;
   c=mix(c,uSunC*(hg(s,.72)*1.1+.055)+uSkyE*.15,smoothstep(uVeil.y,uVeil.z,n)*uVeil.x*smoothstep(.015,.14,d.y));}
  vec4 k=clouds(d);c=c*k.a+k.rgb;}
 vec3 h=normalize(vec3(d.x,0.,d.z)),air=bare(vec3(h.x,.012,h.z)),E=(uSunC*(.30-.25*dot(h,uSunDir))+uSkyE*.8)/PI;
 float far=uHaze.x>0.?(.010+.030*vn(h*2.3+9.)+.008*vn(h*9.+3.)+.0025*vn(h*41.)):-1.,near=.005+.010*vn(h*4.3+21.)+.005*vn(h*19.+5.)+.0045*fbm(h*85.,3);
 c=mix(c,mix(vec3(.055,.070,.045)*E,air,uHaze.x),smoothstep(far+.0011,far-.0011,d.y));
 c=mix(c,mix(vec3(.028,.040,.020)*E*(.6+.8*fbm(vec3(h.xz*170.,d.y*400.),3)),air,uHaze.y),smoothstep(near+.0009,near-.0009,d.y));
 return c;}
#else
// Night: a wet street, lamps on both sides, lit windows far away. What is
// behind the car leaves out the shops across the street: they only shine on it.
uniform float uBehind;
vec3 place(vec3 d){
 vec3 p=roomHit(vec3(0,1,0),d);
 if(p.y<uRoomLo.y+.01)return uFloorL;
 float y=max(d.y,0.),a=atan(d.x,d.z);
 vec3 c=vec3(.0042,.0058,.0115)+vec3(.092,.050,.024)*exp(-y*15.)+vec3(.0120,.0100,.0110)*exp(-y*3.5);
 for(int k=0;k<3;k++){
  float cells=k==0?150.:k==1?96.:58.,x=(a/(2.*PI)+.5)*cells;vec3 r=rnd(ivec3(int(floor(x)),k,7));
  float tall=.012+(k==0?.115:k==1?.085:.050)*r.x*r.x*(.5+.8*vn(vec3(a*2.,float(k),1.)));
  float in_=smoothstep(tall+.0012,tall-.0012,d.y)*step(.03,fract(x))*step(fract(x),.98);
  vec3 wall=k==0?vec3(.020,.019,.027):k==1?vec3(.011,.011,.016):vec3(.0045,.005,.0075);
  vec2 w=vec2(fract(x)*(7.+5.*r.y),d.y*(k==0?300.:k==1?230.:165.));vec3 q=rnd(ivec3(int(floor(w.x)),int(floor(w.y)),int(floor(x))+k*199));
  float on=step(.60+.25*r.z,q.x)*step(.22,fract(w.x))*step(fract(w.x),.80)*step(.28,fract(w.y))*step(fract(w.y),.80);
  c=mix(c,wall+on*mix(vec3(1.,.58,.24),vec3(.70,.85,1.),step(.74,q.y))*(.35+2.2*q.z*q.z),in_);
 }
 // Lamps along far streets.
 {float x=(a/(2.*PI)+.5)*210.;vec3 r=rnd(ivec3(int(floor(x)),5,9));vec2 q=vec2((fract(x)-.5)/210.*2.*PI,d.y-.006-.022*r.y*r.y);
  c+=mix(vec3(1.,.55,.22),mix(vec3(1.,.13,.06),vec3(.75,.9,1.),step(.86,r.z)),step(.74,r.z))*smoothstep(.0030,.0016,length(q))*step(.35,r.x)*(4.+26.*r.y);}
 if(p.y>uRoomHi.y-.01){
  for(int i=-2;i<=2;i++){
   float z=float(i)*8.+2.;
   c+=vec3(1.,.70,.40)*rect(p.xz,vec2(4.6,z),vec2(.42,.16),.05)*95.;
   c+=vec3(1.,.74,.46)*rect(p.xz,vec2(-4.6,z-4.),vec2(.42,.16),.05)*70.;
  }
 }else if(uBehind<.5&&abs(p.x)>uRoomHi.x-.01){
  float side=p.x>0.?0.:1.,z=p.z*.42+side*13.;vec3 r=rnd(ivec3(int(floor(z)),3,int(side)));
  float shop=step(.42,r.x)*rect(vec2(fract(z),p.y),vec2(.5,1.75),vec2(.40,.95),.03);
  c+=mix(vec3(1.,.72,.42),vec3(.55,.80,1.),step(.62,r.y))*shop*(.7+2.2*r.z)*(.65+.35*vn(vec3(p.z*3.,p.y*3.,side)));
  float sign=step(.62,r.z)*rect(vec2(fract(z),p.y),vec2(.5,3.35),vec2(.34,.13),.03);
  c+=mix(vec3(.05,1.,.42),vec3(1.,.12,.30),step(.5,r.x))*sign*3.2;
 }
 return c;}
#endif
`;

  const FILL = `out vec2 vT;void main(){vec2 p=vec2(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.);vT=p*.5+.5;gl_Position=vec4(p,1.,1.);}`;
  const FACE = `
uniform int uFace;
vec3 face(vec2 t){vec2 c=t*2.-1.;
 if(uFace==0)return vec3(1.,-c.y,-c.x);if(uFace==1)return vec3(-1.,-c.y,c.x);if(uFace==2)return vec3(c.x,1.,c.y);
 if(uFace==3)return vec3(c.x,-1.,-c.y);if(uFace==4)return vec3(c.x,-c.y,1.);return vec3(-c.x,-c.y,-1.);}`;
  S.fill = FILL;

  // ---- surroundings into a cube, and its blurred copies
  S.cube = NOISE + FACE + PLACE + `in vec2 vT;out vec4 o;void main(){vec3 d=normalize(face(vT));o=vec4(max(place(d),0.),1.);}`;
  S.sameCube = FACE + `in vec2 vT;out vec4 o;uniform samplerCube tCube;void main(){o=vec4(textureLod(tCube,normalize(face(vT)),0.).rgb,1.);}`;

  // ---- the open air
  S.foamF = NOISE + `in vec2 vT;out vec4 o;uniform float uZ;
vec3 at(ivec3 c,int n,int k){c=((c%n)+n)%n;return rnd(c+ivec3(0,0,k*131));}
// 1 at points strewn about, less the farther from the next of them.
float lump(vec3 p,int n,int k){p*=float(n);ivec3 i=ivec3(floor(p));vec3 f=fract(p);float m=1.;
 for(int z=-1;z<=1;z++)for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){vec3 d=vec3(x,y,z)+at(i+ivec3(x,y,z),n,k)-f;m=min(m,dot(d,d));}
 return 1.-sqrt(m);}
float wave(vec3 p,int n,int k){p*=float(n);ivec3 i=ivec3(floor(p));vec3 f=fract(p),u=f*f*f*(f*(f*6.-15.)+10.);
 #define G(a,b,c) dot(at(i+ivec3(a,b,c),n,k)*2.-1.,f-vec3(a,b,c))
 return mix(mix(mix(G(0,0,0),G(1,0,0),u.x),mix(G(0,1,0),G(1,1,0),u.x),u.y),mix(mix(G(0,0,1),G(1,0,1),u.x),mix(G(0,1,1),G(1,1,1),u.x),u.y),u.z);}
float lumps(vec3 p,int n,int k){return lump(p,n,k)*.625+lump(p,n*2,k+1)*.25+lump(p,n*4,k+2)*.125;}
void main(){vec3 p=vec3(vT,uZ);float w=0.,a=.5;int n=3;for(int i=0;i<5;i++){w+=a*wave(p,n,20+i);a*=.52;n*=2;}
 w=clamp(w*1.05+.5,0.,1.);float l=lumps(p,4,1);o=vec4(clamp((w-(l-1.))/(1.-(l-1.)),0.,1.),l,lumps(p,8,7),w);}`;
  // What grows beside the runway.
  const TURF = `
vec3 turf(vec2 p){float a=vn(vec3(p*.13,1.)),b=vn(vec3(p*.62,5.)),c=vn(vec3(p*2.3,9.)),e=vn(vec3(p*.021,2.));
 return mix(vec3(.070,.088,.030),vec3(.165,.150,.075),clamp(a*.8+e*.7-.35,0.,1.))*(.52+.50*b+.42*c);}
// A meadow: young grass, drier places, clover here and there.
vec3 lawn(vec2 p){float a=vn(vec3(p*.11,1.)),b=vn(vec3(p*.47,5.)),c=vn(vec3(p*1.9,9.)),e=vn(vec3(p*.023,2.));
 return mix(vec3(.046,.078,.020),vec3(.104,.114,.044),clamp(a*.7+e*.8-.42,0.,1.))*(.66+.36*b+.30*c);}
// 0 on the runway, 1 beside it.
float beside(vec2 p){float w=1.1*(vn(vec3(p*.45,3.))-.5)+.5*(vn(vec3(p*2.1,4.))-.5),x=max(abs(p.x)-27.,abs(p.y)-68.)+w,k=max(fwidth(x),.10);return smoothstep(-k,k,x);}
`;
  S.landV = `uniform mat4 uSide;uniform int uKind;uniform vec4 uBox[40];out vec3 vW,vN,vL;flat out vec3 vB;flat out int vK;
void main(){int v=gl_VertexID%6;vec2 q=vec2(v==1||v==2||v==4?1.:-1.,v==2||v==4||v==5?1.:-1.);
 if(uKind==0){vW=vec3(q.x*2500.,0.,q.y*2500.);vN=vec3(0,1,0);vL=vW;vB=vec3(0);vK=-1;}
 else{vec4 a=uBox[gl_InstanceID*2],b=uBox[gl_InstanceID*2+1];int f=gl_VertexID/6,x=f/2;float s=f%2==0?1.:-1.,c=cos(b.w),d=sin(b.w);
  vec3 n=vec3(x==0?s:0.,x==1?s:0.,x==2?s:0.),l=(x==0?vec3(s,q.x,q.y):x==1?vec3(q.x,s,q.y):vec3(q.x,q.y,s))*b.xyz;mat3 r=mat3(c,0,-d,0,1,0,d,0,c);
  vW=a.xyz+r*l;vN=r*n;vL=l;vB=b.xyz;vK=int(a.w);}
 gl_Position=uSide*vec4(vW,1.);}`;
  S.landF = NOISE + AIRY + TURF + `
uniform vec3 uFloorL;in vec3 vW,vN,vL;flat in vec3 vB;flat in int vK;out vec4 o;uniform vec3 uFloorA;uniform float uShore;
void main(){
 vec3 N=normalize(vN),d=vW-vec3(0,1.2,0);float far=length(d);d/=far;vec3 h=normalize(vec3(d.x,0.,d.z)),alb,add=vec3(0);
 vec3 E=uSunC*max(dot(N,uSunDir),0.)+uSkyE*(.5+.5*N.y)+uFloorL*PI*(.5-.5*N.y);
 if(vK<0){
#ifdef LAND
  float r=length(vW.xz)/uShore;alb=lawn(vW.xz/uShore);
#else
  if(uShore>1.5){o=vec4(uFloorL+bare(normalize(vec3(d.x,.04-d.y,d.z)))*.45,1.);return;}
  float r=length(vW.xz);alb=mix(uFloorA*(.86+.28*vn(vec3(vW.xz*.3,1.))),turf(vW.xz),beside(vW.xz));
#endif
  // It is darker under the trees.
  E*=mix(1.,.38,smoothstep(74.,92.,r+9.*(vn(vec3(vW.xz*.16,2.))-.5)));
 }else if(vK<2){
  float y=vW.y,H=vB.y*2.,x=abs(N.x*cos(0.)+0.)<2.?(abs(vL.z)>vB.z-.01?vL.x:vL.z):0.;bool wall=N.y<.5;
  alb=vK==0?vec3(.44,.45,.45):vec3(.31,.245,.205);
  if(wall){
   alb*=.93+.10*vn(vec3(x*.6,y*.15,3.));if(vK==0)alb*=.96+.07*step(.5,fract(x/.9));
   float band=step(H*.60,y)*step(y,H*.80),pane=step(.10,fract(x/1.6))*band;alb=mix(alb,vec3(.03),pane);add+=pane*bare(normalize(reflect(d,N)+vec3(0,.06,0)))*.22;
   float door=step(y,H*.50)*step(fract(x/11.5+.21),.42);alb=mix(alb,vK==0?vec3(.10,.13,.17):vec3(.09,.075,.07),door);
   alb*=y<.5?.55:1.;if(y>H-.42)alb=vec3(.085);
  }else alb=vec3(.12);
 }else alb=vec3(.20,.205,.21);
 vec3 c=alb/PI*E+add;o=vec4(mix(c,bare(vec3(h.x,.012,h.z)),1.-exp(-far/uHaze.z)),1.);}`;
  // Trees made of cards of leaves. Each card knows how much sun and sky still
  // reach its place in the crown, and lets light through from behind.
  S.treeV = NOISE + AIRY + `
uniform mat4 uSide;uniform sampler2D tPlan;uniform int uCards,uFrom;uniform float uBulk;out vec2 vQ;out vec3 vC;flat out float vS;
vec3 way(vec2 r){float y=1.-2.*r.x,a=r.y*2.*PI,k=sqrt(1.-y*y);return vec3(k*cos(a),y,k*sin(a));}
void main(){
 int t=gl_InstanceID/uCards+uFrom,c=gl_InstanceID%uCards;vec4 a=texelFetch(tPlan,ivec2(0,t),0),b=texelFetch(tPlan,ivec2(1,t),0);int s=int(b.y);
 vec2 q=vec2(gl_VertexID==1||gl_VertexID==2||gl_VertexID==4?1.:-1.,gl_VertexID==2||gl_VertexID==4||gl_VertexID==5?1.:-1.);
 vec3 r=rnd(ivec3(c,s,1)),r2=rnd(ivec3(c,s,2)),mid=vec3(a.x,(b.z+a.z)*.5,a.y),ax=vec3(a.w,(a.z-b.z)*.5,a.w),u=way(r.xy),p,n,hue;vec2 size=vec2(.15+.010*a.z)*(.7+.7*r2.z)*uBulk;
 if(b.x==1.){float h=1.-sqrt(r.z),w=(1.-h)*(.66+.34*sin(h*41.+b.w*9.))*(.50+.50*r2.x),k=r.y*2.*PI;p=vec3(cos(k)*w,h*2.-1.,sin(k)*w);n=normalize(vec3(cos(k),.55,sin(k)));hue=mix(vec3(.022,.036,.020),vec3(.036,.052,.026),r2.y);}
 else{int k=int(r.z*13.);vec3 g=rnd(ivec3(k,s,3)),g2=rnd(ivec3(k,s,4));float w=.27+.24*g2.x;vec3 m=way(g.xy)*(1.-w)*pow(g.z,.4);p=m+u*w*(.66+.42*r2.x);n=normalize(u+m*.9);
  hue=mix(vec3(.036,.066,.018),vec3(.092,.104,.030),clamp(b.w*.75+.5*(r2.y-.4),0.,1.));if(b.x>1.5)hue=mix(hue,vec3(.045,.050,.024),.55);}
 if(c>5&&c<76){if(b.x==1.){float h=1.-sqrt(r.z);p=vec3(u.x*(1.-h)*.42,h*2.-1.,u.z*(1.-h)*.42);}else p=u*pow(r.z,.4)*.66;size*=(b.x==1.?2.2:3.1)/sqrt(uBulk);}
 vec3 P=mid+p*ax,sd=uSunDir/ax;float A=dot(sd,sd),B=dot(p,sd),C=min(dot(p,p)-1.,0.),through=exp(-(sqrt(max(B*B-A*C,0.))-B)/A*.40)*(.22+.78*smoothstep(-.35,.55,dot(u,uSunDir)));
 float sky=mix(.22,1.,smoothstep(.40,1.05,length(p)))*(.50+.50*n.y);
 vec3 v=normalize(P-vec3(0,1.2,0));float back=pow(max(dot(v,uSunDir),0.),3.);
 vC=hue/PI*(uSunC*through*(.85+vec3(2.6,3.0,1.2)*back)+uSkyE*sky)*(.70+.6*r2.z);
 // The first cards are the trunk.
 if(c<6&&b.x<1.5){float H=b.z+(a.z-b.z)*.5;P=vec3(a.x,(float(c)+.5)/6.*H,a.y);size=vec2(.016*a.z*(1.-.09*float(c)),H/11.);vC=vec3(.060,.050,.040)/PI*(uSunC*.25*max(dot(normalize(-v.xz),normalize(uSunDir.xz)),0.)+uSkyE*.35);vS=-1.;}
 else vS=r2.y;
 float far=distance(P,vec3(0,1.2,0));vec3 h=normalize(vec3(v.x,0.,v.z));vC=mix(vC,bare(vec3(h.x,.012,h.z)),1.-exp(-far/uHaze.z));
 vec3 x=normalize(cross(vec3(0,1,0),v)),y=cross(v,x);P+=(x*q.x*size.x+y*q.y*size.y);vQ=q;gl_Position=uSide*vec4(P,1.);}`;
  S.treeF = `in vec2 vQ;in vec3 vC;flat in float vS;out vec4 o;void main(){if(vS>=0.&&length(vQ)>.74+.26*sin(atan(vQ.y,vQ.x)*5.+vS*40.))discard;o=vec4(vC,1.);}`;

  // ---- an old runway: stones in tar, and what lies over them
  S.stonesA = NOISE + `in vec2 vT;out vec4 o;
void lay(int n,float big,int k,float few,inout float top,inout float tone){vec2 q=vT*float(n);ivec2 i=ivec2(floor(q));
 for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){ivec2 c=i+ivec2(x,y),m=((c%n)+n)%n;vec3 r=rnd(ivec3(m,k)),s=rnd(ivec3(m,k+50));if(s.z<few)continue;
  vec2 d=q-(vec2(c)+.5+(r.xy-.5)*.75);float a=atan(d.y,d.x)+s.x*6.3,w=big*(.60+.52*r.z)*(1.+.15*cos(a*3.+s.y*9.)+.09*cos(a*5.+s.x*17.)),l=length(d)/w;
  if(l<1.){float h=(.62+.38*s.x)*min(1.,(1.-l*l)*2.6);if(h>top){top=h;tone=mix(.13,.36,pow(s.y,1.5))*(r.x>.93?1.7:1.)*(r.y>.90?.5:1.);}}}}
float soft(vec2 p,int n,int k){p*=float(n);vec2 i=floor(p),f=p-i;f=f*f*(3.-2.*f);ivec2 c=ivec2(i);
 #define Q(a,b) rnd(ivec3((((c+ivec2(a,b))%n)+n)%n,k)).x
 return mix(mix(Q(0,0),Q(1,0),f.x),mix(Q(0,1),Q(1,1),f.x),f.y);}
void main(){float top=.12+.10*soft(vT,240,3),tone=.075+.05*soft(vT,300,4);lay(66,.56,11,.12,top,tone);lay(118,.52,12,.10,top,tone);lay(210,.50,13,.10,top,tone);
 tone*=.80+.40*soft(vT,9,6);o=vec4(tone/.6,top,0.,1.);}`;
  S.stonesB = `in vec2 vT;out vec4 o;uniform sampler2D tA;
float h(vec2 d){return texture(tA,vT+d/1024.).g;}
void main(){vec4 a=texture(tA,vT);vec2 s=vec2(h(vec2(1,0))-h(vec2(-1,0)),h(vec2(0,1))-h(vec2(0,-1)));float low=0.;for(int i=0;i<8;i++){float t=float(i)*.7854;low+=max(h(vec2(cos(t),sin(t))*4.)-a.g,0.);}
 o=vec4(a.r*(1.-.55*min(low*.45,1.)),a.g,s*.62+.5);}`;
  // Grass from above, a metre and a half of it: each blade bends from its root
  // to its tip, the higher one covers the lower. Then `stonesB`, as for stones.
  S.turfF = NOISE + `in vec2 vT;out vec4 o;
void lay(int n,int k,float far,float wide,float low,float high,inout float top,inout float tone){vec2 q=vT*float(n);ivec2 i=ivec2(floor(q));
 for(int y=-2;y<=2;y++)for(int x=-2;x<=2;x++){ivec2 c=i+ivec2(x,y),m=((c%n)+n)%n;for(int j=0;j<3;j++){
  vec3 r=rnd(ivec3(m,k+j*17)),s=rnd(ivec3(m,k+j*17+7)),z=rnd(ivec3(m,k+j*17+11));vec2 w=q-vec2(c)-r.xy;float t=r.z*2.*PI,L=far*(.50+.85*s.x),b=(s.y-.5)*1.5;vec2 d=vec2(cos(t),sin(t));
  float u=dot(w,d)/L;if(u<0.||u>1.)continue;float v=dot(w,vec2(-d.y,d.x))-b*L*u*u*.5,W=wide*(.7+.6*z.x)*(1.-u*u*u)*(.45+.55*min(1.,u*5.));float a=abs(v)/W;if(a>1.)continue;
  float h=low+(high-low)*(s.z*.55+.45)*sin(min(u*1.75,1.57))*(1.-.22*u*u)+.03*(1.-a*a);if(h>top){top=h;tone=(.20+.62*pow(u,.75))*(.66+.62*z.y)*(1.-.26*exp(-a*a*14.))*(z.z>.95?1.5:1.);}}}}
void main(){float top=.05,tone=.10+.06*rnd(ivec3(ivec2(vT*300.),3)).x;lay(22,11,1.5,.050,.05,.55,top,tone);lay(26,31,1.4,.050,.10,.72,top,tone);lay(30,51,1.6,.052,.15,.90,top,tone);lay(20,71,1.35,.040,.25,1.,top,tone);o=vec4(tone,top,0.,1.);}`;
  // 26 m of it: how the tone changes, cracks and seams, where water stands, tar.
  S.macroF = NOISE + `in vec2 vT;out vec4 o;
float soft(vec2 p,ivec2 n,int k){p*=vec2(n);vec2 i=floor(p),f=p-i;f=f*f*f*(f*(f*6.-15.)+10.);ivec2 c=ivec2(i);
 #define Q(a,b) rnd(ivec3((((c+ivec2(a,b))%n)+n)%n,k)).x
 return mix(mix(Q(0,0),Q(1,0),f.x),mix(Q(0,1),Q(1,1),f.x),f.y);}
float many(vec2 p,int n,int k,int o){float s=0.,a=.5,w=0.;for(int i=0;i<o;i++){s+=a*soft(p,ivec2(n),k+i);w+=a;a*=.55;n*=2;}return s/w;}
// How far it is to the nearest line between cells, in cells.
float split(vec2 p,int n,int k){p*=float(n);ivec2 i=ivec2(floor(p));vec2 f=fract(p),b,m;float l=9.;
 for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){ivec2 c=ivec2(x,y);vec2 d=vec2(c)+rnd(ivec3((((i+c)%n)+n)%n,k)).xy-f;float q=dot(d,d);if(q<l){l=q;m=d;b=vec2(c);}}
 l=9.;for(int y=-2;y<=2;y++)for(int x=-2;x<=2;x++){ivec2 c=ivec2(b)+ivec2(x,y);vec2 d=vec2(c)+rnd(ivec3((((i+c)%n)+n)%n,k)).xy-f;if(dot(m-d,m-d)>1e-5)l=min(l,dot(.5*(m+d),normalize(d-m)));}
 return l;}
void main(){const float W=26.;vec2 p=vT;
 float tone=many(p,3,1,6),run=soft(p,ivec2(34,3),21)*.6+soft(p,ivec2(70,5),22)*.4,fleck=many(p,40,31,4);
 vec2 w=(vec2(many(p,14,41,5),many(p,14,51,5))-.5)*.050+(vec2(many(p,90,61,3),many(p,90,71,3))-.5)*.006;
 float some=smoothstep(.44,.56,many(p,4,81,3)),a=split(p+w,7,91)*W/7.,b=split(p+w*.7,31,95)*W/31.,wide=.0045+.010*many(p,24,83,2);
 float crack=some*(1.-smoothstep(wide,wide+.012,a));crack=max(crack,smoothstep(.60,.68,many(p,5,84,3))*(1.-smoothstep(.003,.012,b))*.75);
 // Seams between the strips it was laid in, and joints across.
 float x=(p.x+(many(vec2(p.y,.3),20,85,3)-.5)*.0016)*6.,sx=abs(fract(x+.5)-.5)*W/6.,z=(p.y+(many(vec2(.7,p.x),20,86,3)-.5)*.0016)*2.,sz=abs(fract(z+.5)-.5)*W/2.;
 float seam=1.-smoothstep(.006,.022,min(sx,sz)),mend=many(p,9,87,2);
 float edge=(many(p,60,88,3)-.5)*.030,tar=max(1.-smoothstep(.034,.046,min(sx,sz)+edge),step(.53,mend)*some*(1.-smoothstep(.030,.042,a+edge)));
 float strip=rnd(ivec3(int(floor(x+.5))%6,3,5)).x;
 // Oil, rubber, rust: a few dark spots.
 float spot=smoothstep(.70,.80,many(p,26,89,3))*.5+smoothstep(.64,.76,many(p,6,90,4))*.35;
 float t=.5+(tone-.5)*1.0+(run-.5)*.34+(strip-.5)*.22+(fleck-.5)*.34;t*=1.-spot*.55;
 o=vec4(clamp(t,0.,1.),clamp(max(crack,seam*.85),0.,1.),clamp(many(p,4,101,5)*.8+fleck*.2,0.,1.),clamp(tar,0.,1.));}`;
  S.blurCube = NOISE + FACE + `
in vec2 vT;out vec4 o;uniform samplerCube tCube;uniform float uRough,uSize;
void main(){vec3 n=normalize(face(vT));
 if(uRough<.001){o=vec4(textureLod(tCube,n,0.).rgb,1.);return;}
 vec3 u=normalize(cross(abs(n.y)<.99?vec3(0,1,0):vec3(1,0,0),n)),w=cross(n,u);
 float a=uRough*uRough;vec3 s=vec3(0);float k=0.;const int N=72;
 float turn=0.;
 for(int i=0;i<N;i++){
  float x=(float(i)+.5)/float(N),t=float(i)*2.39996323+turn;
  float ct=sqrt((1.-x)/(1.+(a*a-1.)*x)),st=sqrt(max(0.,1.-ct*ct));
  vec3 h=u*(st*cos(t))+w*(st*sin(t))+n*ct,l=2.*ct*h-n;float nl=dot(n,l);
  if(nl>0.){
   float q=(a*a-1.)*ct*ct+1.,D=a*a/(PI*q*q),pdf=D*.25;
   float lod=max(0.,.5*log2((1./(float(N)*pdf))/(4.*PI/(6.*uSize*uSize)))+.8);
   vec3 c=textureLod(tCube,l,lod).rgb;s+=c*nl;k+=nl;}
 }
 o=vec4(s/max(k,1e-4),1.);}`;

  // ---- pictures that repeat: clumps of mud, grain, scratches, drops
  S.detail = NOISE + `
in vec2 vT;layout(location=0)out vec4 o;layout(location=1)out vec4 o2;uniform sampler2D tA;
float lat(vec2 p,float n,float z){vec2 i=floor(p),f=p-i;f=f*f*(3.-2.*f);
 #define L(a,b) rnd(ivec3(int(mod(i.x+a,n)),int(mod(i.y+b,n)),int(z))).x
 return mix(mix(L(0.,0.),L(1.,0.),f.x),mix(L(0.,1.),L(1.,1.),f.x),f.y);}
float fb(vec2 t,float n,int k,float z){float s=0.,a=.5,w=0.;for(int i=0;i<k;i++){s+=a*lat(t*n,n,z+float(i));w+=a;a*=.55;n*=2.;}return s/w;}
float blobs(vec2 t,float n,float z,float big){vec2 p=t*n,c=floor(p);float m=0.;
 for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){vec2 q=c+vec2(x,y);vec3 r=rnd(ivec3(int(mod(q.x,n)),int(mod(q.y,n)),int(z)));
  float d=length(p-q-r.xy),s=big*(.25+.75*r.z*r.z);m=max(m,1.-d/s);}
 return max(m,0.);}
void main(){
 vec2 t=vT;vec2 w=t+.012*vec2(fb(t,24.,3,40.)-.5,fb(t,24.,3,50.)-.5);
 float big=fb(w,7.,6,1.),fine=fb(w,40.,4,11.);
 float dr=max(blobs(w,26.,3.,.75),max(blobs(w,58.,4.,.7)*.9,blobs(w,120.,5.,.62)*.75));
 float mud=smoothstep(.22,.80,big)*.72+smoothstep(.25,.8,fine)*.16+dr*.40-.10;
 float grain=smoothstep(.25,.75,fb(t,96.,4,21.))*.6+smoothstep(.3,.7,fb(t,9.,5,31.))*.4;
 vec4 b=texture(tA,t);
 // Where the paint chips once it is badly worn: low, so only edges get there.
 float chip=smoothstep(.46,.74,fb(t+.02*vec2(fb(t,60.,2,61.),fb(t,60.,2,62.)),30.,4,63.))*.62+blobs(t,44.,66.,.62)*.30;
 o=vec4(clamp(mud,0.,1.),clamp(grain,0.,1.),max(b.x,min(chip,.60)),b.y);o2=vec4(b.zw,0.,1.);}`;
  // Slopes of mud and drops, so one look tells which way they face.
  S.slope = `in vec2 vT;out vec4 o;uniform sampler2D tA,tB;uniform float uSize;
void main(){float e=1./uSize;float a=texture(tA,vT+vec2(e,0)).r,b=texture(tA,vT-vec2(e,0)).r,c=texture(tA,vT+vec2(0,e)).r,d=texture(tA,vT-vec2(0,e)).r;
 o=vec4(vec2(a-b,c-d)+.5,texture(tB,vT).rg);}`;
  S.peel = NOISE + `in vec2 vT;out vec4 o;
float way(vec2 i,vec2 a,vec2 f,float n,float z){float t=rnd(ivec3(int(mod(i.x+a.x,n)),int(mod(i.y+a.y,n)),int(z))).x*2.*PI;return dot(vec2(cos(t),sin(t)),f-a);}
float wave(vec2 p,float n,float z){vec2 i=floor(p),f=p-i,u=f*f*f*(f*(f*6.-15.)+10.);
 return mix(mix(way(i,vec2(0,0),f,n,z),way(i,vec2(1,0),f,n,z),u.x),mix(way(i,vec2(0,1),f,n,z),way(i,vec2(1,1),f,n,z),u.x),u.y);}
// Heights in the same measure for every size of wave, so slopes grow with 1/size.
float h(vec2 t){return wave(t*45.,45.,1.)/45.*.62+wave(t*83.,83.,2.)/83.*.40+wave(t*13.,13.,3.)/13.*.42;}
void main(){float e=.5/512.;o=vec4(vec2(h(vT+vec2(e,0))-h(vT-vec2(e,0)),h(vT+vec2(0,e))-h(vT-vec2(0,e)))/(2.*e)*.32+.5,0.,1.);}`;

  // ---- dents: what they do to a place and to the way it faces
  const DENT = `
uniform sampler2D tDents;uniform float uDentN;
float dn(vec3 p,out vec3 g){vec3 i=floor(p),f=p-i,u=f*f*(3.-2.*f),du=6.*f*(1.-f);ivec3 c=ivec3(i);
 #define R(a0,a1,a2) rnd(c+ivec3(a0,a1,a2)).x
 float a=R(0,0,0),b=R(1,0,0),d=R(0,1,0),e=R(1,1,0),h=R(0,0,1),k=R(1,0,1),l=R(0,1,1),m=R(1,1,1);
 float k0=a,k1=b-a,k2=d-a,k3=h-a,k4=a-b-d+e,k5=a-d-h+l,k6=a-b-h+k,k7=-a+b+d-e+h-k-l+m;
 g=du*vec3(k1+k4*u.y+k6*u.z+k7*u.y*u.z,k2+k5*u.z+k4*u.x+k7*u.z*u.x,k3+k6*u.x+k5*u.y+k7*u.x*u.y);
 return k0+k1*u.x+k2*u.y+k3*u.z+k4*u.x*u.y+k5*u.y*u.z+k6*u.z*u.x+k7*u.x*u.y*u.z;}
// How far a place is pushed in, and the slope of that.
float dent(vec3 q,int i,out vec3 g,out vec3 way){
 vec4 a=texelFetch(tDents,ivec2(i,0),0),b=texelFetch(tDents,ivec2(i,1),0);way=b.xyz;g=vec3(0);
 vec3 d=q-a.xyz;float s=dot(d,d)/(a.w*a.w);if(s>=1.)return 0.;
 float k=1.-s,f=k*k*k,df=-6.*k*k/(a.w*a.w);
 vec3 gn;float n=dn(q*(2.6/a.w)+a.xyz*31.,gn);gn*=2.6/a.w;
 float w=.62+.76*n;g=(d*df*w+f*.76*gn)*b.w;return f*w*b.w;}
`;

  // ---- a belt that runs (belts.js): the turn and the way of every link. The
  // number of a corner's link comes as the fourth of its direction.
  const BELT = `uniform sampler2D tBelt;uniform vec4 uBelt;
vec3 turned(vec4 q,vec3 v){return v+2.*cross(q.xyz,cross(q.xyz,v)+q.w*v);}
int linkOf(float w){return int(w*32767.+.5);}
vec4 carry(int k,out vec3 t){t=vec3(0);if(uBelt.x<.5)return vec4(0,0,0,1);ivec2 p=ivec2(k*2,int(uBelt.x+.5)-1);t=texelFetch(tBelt,p+ivec2(1,0),0).xyz;return texelFetch(tBelt,p,0);}
`;

  // A wheel that has turned keeps the light of the place, not of its corners:
  // `tRound` has for each wheel what light lies where round its axle, by the
  // way a face looks and how far out it is (rows), and by the angle (columns).
  // The middle has no angle and stays as it is (row -1).
  const HUB = `uniform vec4 uHub,uHubA;uniform float uHubT;uniform highp sampler2D tRound;
int hubRow(vec3 p,vec3 n,out float a){vec3 d=p-uHub.xyz,k=uHubA.xyz,r=d-k*dot(d,k),x=normalize(cross(abs(k.y)<.9?vec3(0,1,0):vec3(0,0,1),k));float R=length(r),u=dot(n,k),v=R>1e-5?dot(n,r)/R:0.,s=R/uHubA.w;
 if(s<.03)return -1;a=fract(atan(dot(r,cross(k,x)),dot(r,x))/6.2831853);return (abs(u)>.7?(u>0.?0:1):v>.5?2:v<-.5?3:4)*4+(s<.5?0:s<.8?1:s<.93?2:3)+20*(int(uHub.w+.5)-1);}
// What lies there: light, and how open it is. Below zero: nothing does.
vec4 hubLight(float a,int r){a=a*24.-.5;float f=floor(a);int c=(int(f)+24)%24,d=(c+1)%24;vec4 s=mix(texelFetch(tRound,ivec2(c,r),0),texelFetch(tRound,ivec2(d,r),0),a-f);float o=mix(texelFetch(tRound,ivec2(c+24,r),0).r,texelFetch(tRound,ivec2(d+24,r),0).r,a-f);return s.w>.999?vec4(s.rgb,o):vec4(-1);}
`;

  // ---- the car
  S.carV = NOISE + DENT + BELT + HUB + `
layout(location=0)in vec3 aP;layout(location=1)in vec4 aN;layout(location=2)in vec4 aU;
uniform mat4 uVP,uAnim,uWas;uniform sampler2D tBake,tLean,tRoom,tPts;uniform float uMirror,uSoft,uShineK,uRowsP,uSpill,uGround;uniform vec2 uAll;
out vec3 vP,vNo,vW,vM,vR;out vec4 vU;out vec4 vE;flat out vec4 vQ;flat out int vK;
// The light worked out for this corner. A belt's links take that of the place
// they are at now, between the two links that lay there.
int nA,nB;float nT;
vec4 lit(sampler2D t,int r){vec4 a=texelFetch(t,ivec2(nA&1023,(nA>>10)+r),0);return nT>0.?mix(a,texelFetch(t,ivec2(nB&1023,(nB>>10)+r),0),nT):a;}
#ifdef PHOTO
out vec3 vL;
#endif
void main(){
 vec3 q=aP;
 if(uSoft>.5)for(int i=0;i<int(uDentN);i++){vec3 g,w;float h=dent(aP,i,g,w);q+=w*h;}
 vec3 far;vK=linkOf(aN.w);vQ=carry(vK,far);if(uBelt.x>.5)q=turned(vQ,q)+far;
 vec4 w=uAnim*vec4(q,1.);vP=aP;vNo=aN.xyz;vW=w.xyz;vU=aU;
 nA=nB=gl_VertexID;nT=0.;if(uBelt.x>.5&&uBelt.z>.5){int n=int(uBelt.y),s=int(uBelt.z),on=int(uBelt.w);nT=uBelt.w-float(on);nA+=((vK+on)%n-vK)*s;nB+=((vK+on+1)%n-vK)*s;}
 vE=lit(tBake,0);
 if(uHub.w>.5){float a;int r=hubRow(aP,normalize(aN.xyz),a);vec4 was=r<0?vec4(-1):hubLight(a,r),now=r<0?was:hubLight(a+uHubT,r);if(was.a>=0.&&now.a>=0.)vE=mix(vE,now*clamp((vE+1e-4)/(was+1e-4),.35,2.5),smoothstep(0.,.05,.5-abs(fract(uHubT)-.5)));}
 vM=mat3(uWas)*lit(tLean,0).xyz;vR=lit(tRoom,0).rgb;if(nB!=nA)vM=turned(vec4(-vQ.xyz,vQ.w),vM);
 // Light of the lamps: what burns, and what blinks.
 int r=int(uRowsP);vec3 l=(lit(tPts,r*3).rgb*uAll.x+lit(tPts,r*4).rgb*uAll.y)*uShineK*uSpill;vE.rgb=vE.rgb*uAll.x+l;
#ifdef PHOTO
 vL=l;
#endif
 if(uMirror<0.)w.y=2.*uGround-w.y;gl_Position=uVP*w;}`;
  // The light of a wheel's corners into its rows; the second time how open they lie.
  S.roundV = HUB + `layout(location=0)in vec3 aP;layout(location=1)in vec4 aN;uniform sampler2D tBake;uniform vec2 uSize;flat out vec4 vA;
void main(){int i=gl_VertexID;vec4 e=texelFetch(tBake,ivec2(i&1023,i>>10),0);float a=0.;int r=hubRow(aP,normalize(aN.xyz),a);if(r<0)r=9999;
 gl_Position=vec4((vec2(floor(a*23.999)+uHubT*24.,r)+.5)/uSize*2.-1.,0.,1.);gl_PointSize=1.;vA=uHubT>.5?vec4(e.a,0,0,0):vec4(e.rgb,1);}`;
  S.roundF = `flat in vec4 vA;out vec4 o;void main(){o=vA;}`;
  // Then the mean, softly over some twenty degrees: single bolts do not show.
  S.roundSoftF = `out vec4 o;uniform sampler2D tA;void main(){ivec2 p=ivec2(gl_FragCoord.xy);int half_=p.x/24*24;vec4 s=vec4(0);float w=0.;
 for(int j=-5;j<=5;j++){int c=(p.x+j+48)%24;float k=exp(-.5*float(j*j)/1.78);s+=k*texelFetch(tA,ivec2(c+half_,p.y),0);w+=k*texelFetch(tA,ivec2(c,p.y),0).a;}o=w>0.?vec4(s.rgb/w,1):vec4(0);}`;
  S.depthV = NOISE + DENT + BELT + `
layout(location=0)in vec3 aP;layout(location=1)in vec4 aN;uniform mat4 uVP,uAnim;uniform float uSoft;
void main(){vec3 q=aP;if(uSoft>.5)for(int i=0;i<int(uDentN);i++){vec3 g,w;float h=dent(aP,i,g,w);q+=w*h;}
 if(uBelt.x>.5){vec3 t;vec4 r=carry(linkOf(aN.w),t);q=turned(r,q)+t;}
 gl_Position=uVP*(uAnim*vec4(q,1.));}`;
  S.none = `void main(){}`;
  // The same for what is cut out of a picture.
  S.depthCutV = S.depthV.replace('uniform mat4 uVP,uAnim;', 'layout(location=2)in vec4 aU;uniform mat4 uVP,uAnim;out vec4 vU;').replace('vec3 q=aP;', 'vec3 q=aP;vU=aU;');
  S.depthCutF = `in vec4 vU;uniform sampler2D tBase;uniform vec3 uCut;void main(){if(texture(tBase,(uCut.y>1.5?vU.zw:vU.xy)*uCut.z).a<uCut.x)discard;}`;

  // Light on a place: the sun with soft shadows, the floor, the surroundings.
  const LIGHT = `
uniform samplerCube tEnv;uniform sampler2DShadow tShade;uniform sampler2D tShadeZ,tFloorE;
uniform vec3 uEye,uSun,uSunC;uniform vec3 uSH[9];
// The shadow of the sun: the whole vehicle in one map, and up to two more of
// what one sees from close by, one over the other in the same picture. For
// each: how much nearer the sun counts, how far to look for what is in the
// way, how fast an edge gets soft, how far off its place a point is asked.
uniform mat4 uSunM[3];uniform vec4 uSunS[3];uniform vec3 uSunT;
uniform vec4 uRoomLo,uRoomHi,uFloorR;uniform vec3 uFloorA,uFloorE0;uniform float uSeed,uLods;
// How big the vehicle is (a car is 1; rooms are built to its measure), how high
// the ground lies, and whether that is water.
uniform float uBig,uGround,uWater;
// How far it was lifted since the light on the floor was worked out.
uniform float uDrift,uFloorLod;
// One over how far the things on the horizon are.
uniform float uNearTo;
// How much is drawn of the indicators' light (y) and of all other light (x).
uniform vec2 uAll;
vec3 shE(vec3 n){return max(vec3(0),uSH[0]+uSH[1]*n.y+uSH[2]*n.z+uSH[3]*n.x+uSH[4]*(n.x*n.y)+uSH[5]*(n.y*n.z)+uSH[6]*(3.*n.z*n.z-1.)+uSH[7]*(n.x*n.z)+uSH[8]*(n.x*n.x-n.y*n.y));}
float sunSeen(vec3 P,vec3 N){
 if(uSunS[0].w<=0.)return 1.;
 int m=int(uSunT.x)-1;vec3 q=vec3(0);
 for(int i=0;i<3;i++){q=(uSunM[m]*vec4(P+N*uSunS[m].w,1.)).xyz;if(m==0)break;float e=uSunS[m].y+.002;if(all(greaterThan(q.xy,vec2(e)))&&all(lessThan(q.xy,vec2(1.-e))))break;m--;}
 if(any(lessThan(q,vec3(.002)))||any(greaterThan(q,vec3(.998))))return 1.;
 vec4 S=uSunS[m];float a=fract(ign(gl_FragCoord.xy)+uSeed*.61803399)*2.*PI,zb=0.,k=0.,wide=S.y,row=float(m);vec2 as=vec2(1.,m==0?uSunT.z:1.);
 #define AT(o) vec2(q.x+(o).x,(clamp(q.y+(o).y*as.y,.0005,.9995)+row)*uSunT.y)
 for(int i=0;i<12;i++){float z=textureLod(tShadeZ,AT(vogel(i,12.,a)*wide),0.).r;if(z<q.z-S.x){zb+=z;k+=1.;}}
 if(k<.5)return 1.;
 float pen=clamp((q.z-zb/k)*S.z,.0009,wide),s=0.;
 for(int i=0;i<20;i++)s+=texture(tShade,vec3(AT(vogel(i,20.,a)*pen),q.z-S.x));
 return s/20.;}
vec4 floorAt(vec2 p,float lod){vec2 t=(p-uFloorR.xy)/uFloorR.zw*.5+.5;vec2 e=abs(t-.5)*2.;float k=smoothstep(1.,.86,max(e.x,e.y));
 return mix(vec4(uFloorE0,1.),textureLod(tFloorE,clamp(t,0.,1.),max(max(lod,uFloorLod),log2(1.+60.*uDrift))),k*(1.-.7*uDrift));}
// What lies in the direction R from P. Rooms are near: go to their wall.
vec3 around(vec3 P,vec3 R,float rough){
 vec3 d=R,p=vec3(P.x,P.y-uGround,P.z)/uBig;
 if(uRoomHi.w>.5){vec3 q=vec3(clamp(p.x,uRoomLo.x*.8,uRoomHi.x*.8),clamp(p.y,.02,uRoomHi.y*.8),clamp(p.z,uRoomLo.z*.8,uRoomHi.z*.8));
  vec3 t=max((uRoomLo.xyz-q)/R,(uRoomHi.xyz-q)/R);d=normalize(q+R*min(min(t.x,t.y),t.z)-vec3(0,1,0));
  // Far out in a street the walls are just a view to all sides.
  if(uRoomHi.w>1.5)d=normalize(mix(d,R,smoothstep(.4,1.,max(abs(p.x)/uRoomHi.x,abs(p.z)/uRoomHi.z))));}
 // Outdoors trees and halls stand round the place, not at the end of the world.
 else d=normalize(vec3(p.x,p.y-1.2,p.z)*uNearTo+R/max(length(R.xz),.10));
 float lod=uLods*rough*(1.7-.7*rough);
 vec3 c=textureLod(tEnv,d,lod).rgb;
 float w=smoothstep(.03+rough*.35,-.05-rough*.35,R.y);
 if(w>0.){float t=max(p.y,.01)/max(-R.y,.05);vec2 h=p.xz+R.xz*t;vec4 e=floorAt(h*uBig,1.5+min(rough*t*7.,5.));
  vec3 f=uFloorA/PI*(e.rgb+uSunC*max(uSun.y,0.)*e.a);
  // Water sends back the sky, more of it the flatter one looks.
  if(uWater>.5)f=f*.5+(.02+.98*pow(1.-clamp(-R.y,0.,1.),5.))*textureLod(tEnv,normalize(vec3(R.x,max(-R.y,.05),R.z)),max(lod,1.2)).rgb*mix(.4,1.,e.g/max(uFloorE0.g,1e-4));
  float far=smoothstep(7.,26.,length(h));
  // Outdoors the picture has the ground far out in it.
  if(uRoomHi.w<.5&&uWater<.5){w=smoothstep(.0+rough*.35,-.02-rough*.35,R.y);c=mix(c,f,w*(1.-smoothstep(16.,40.,length(h))));}
  else{f=mix(f,textureLod(tEnv,vec3(d.x,.0,d.z),max(lod,3.)).rgb,far*.8);c=mix(c,f,w);}}
 return c*uAll.x;}
#ifdef WATER
uniform sampler2D tHull;uniform vec4 uHullR;uniform vec3 uSea;
// Is a place of the water's surface outside the hull? Inside a boat is dry.
bool outside(vec2 p){vec2 t=(p-uHullR.xy)/uHullR.zw*.5+.5;return any(lessThan(t,vec2(0)))||any(greaterThan(t,vec2(1)))||textureLod(tHull,t,0.).r>.10;}
// What comes up out of deep water.
vec3 deep(vec2 p){vec4 e=floorAt(p,1.);return uFloorA*(.5/PI)*(e.rgb+uSunC*max(uSun.y,0.)*e.a)*uAll.x;}
#endif
vec2 dfg(float nv,float r){vec4 q=r*vec4(-1,-.0275,-.572,.022)+vec4(1,.0425,1.04,-.04);float a=min(q.x*q.x,exp2(-9.28*nv))*q.x+q.y;return vec2(-1.04,1.04)*a+q.zw;}
float ggx(float nh,float a){float d=(nh*a*nh-nh)*nh+1.;return a/(PI*d*d);}
float smith(float nv,float nl,float a){return .5/max(nl*sqrt((nv-nv*a)*nv+a)+nv*sqrt((nl-nl*a)*nl+a),1e-5);}
float openTo(float nv,float ao,float r){return clamp(pow(nv+ao,exp2(-16.*r-1.))-1.+ao,0.,1.);}
`;

  const NEAR = `
// In and round the lamps a pass of its own follows the rays (\`S.sparkF\`).
uniform vec4 uNear[4],uBeam[4],uBeamD[4],uSig,uBeat,uFlash;uniform float uTraced;
// What a lamp gives now. While a signal runs on its side (\`uSig\`: how bright,
// how far out; left, then right) a strip belongs to it. A flashing light burns
// when its place in the round has its turn (uBeat, uFlash).
vec3 glowNow(vec3 still,vec4 turn,float along,float x){
 if(turn.w>3.5){vec4 d=abs(fract(uBeat-along+.5)-.5);float m=min(min(d.x,d.y),min(d.z,d.w));return still*uAll.x+turn.rgb*(min(dot(vec4(lessThan(d,vec4(m+.004))),uFlash),1.)*uAll.y);}
 if(turn.w>.5&&along>=0.){vec2 s=turn.w<1.5||(turn.w>2.5&&x>0.)?uSig.xy:uSig.zw;if(s.y>=0.)return turn.rgb*(s.x*smoothstep(0.,.05,s.y*1.05-along)*uAll.y);}
 return still*uAll.x;}
float lampNear(vec3 p){float k=0.;if(uTraced>.5)for(int i=0;i<4;i++)k=max(k,1.-smoothstep(.80,1.,distance(p,uNear[i].xyz)/max(uNear[i].w,1e-3)));return k;}
int domeAt(vec3 p,out vec3 c,out vec4 f){for(int i=0;i<4;i++)if(uBeam[i].w>0.){f=vec4(uBeamD[i].xyz,uBeam[i].w);c=p-uBeam[i].xyz;float x=dot(c,f.xyz);if(abs(x)<f.w*.42&&length(c-f.xyz*x)<f.w*1.01)return i;}return -1;}
`;

  // What the file says of a place. Another paint goes under the dirt that its
  // pictures show: as much as one sees of the clean paint takes the new
  // colour, what lies on it stays. How much lies there the lacquer's picture
  // tells, or else how much duller the place is than the clean paint.
  // Walls have tiles of true size for their colour, and what weather left there
  // is a picture of its own: it stands where others keep the one that glows.
  const SKIN = `
uniform vec4 uM[13];uniform sampler2D tBase,tMR,tEmi;
vec2 setOf(float k){return k>1.5?vU.zw:vU.xy;}
vec3 repaint(vec3 p,vec3 now,float on){vec3 was=max(uM[9].rgb,vec3(.002)),k=p/was;float q=min(k.r,min(k.g,k.b)),s=min(q,on<0.?1.2:1.15*(1.-on));vec3 r=max(p-s*was,0.);
 if(on>=0.)return now*s+r*smoothstep(0.,.3,on);
 return now*s*(1.-clamp(dot(r,vec3(.3,.6,.1))*6.,0.,1.)*smoothstep(1.2,2.5,q))+r;}
void skin(out vec4 base,out float metal,out float rough,out float coat){
 base=uM[0];metal=uM[1].x;rough=uM[1].y;coat=uM[1].z;bool other=uM[9].w>.5;float on=-1.;
 if(uM[5].y>.5){vec4 t=texture(tMR,setOf(uM[5].y)*uM[8].x);
  if(uM[8].w>.5){coat*=t.r;on=1.-t.r;}
  if(other){vec2 q=t.gb*uM[10].zw;float far=q.x-uM[10].x;if(on<0.)on=smoothstep(.06,.42,far);rough=mix(clamp(rough+far,.02,1.),q.x,on);metal=mix(metal,q.y,on);}
  else{rough*=t.g;metal*=t.b;}}
 if(uM[5].x>.5){vec4 t=texture(tBase,setOf(uM[5].x)*uM[6].w);if(other)base.rgb=repaint(t.rgb,base.rgb,on);else base*=t;}
 if(uM[6].x<-.5)base.rgb*=texture(tEmi,setOf(-uM[6].x)*uM[8].z).rgb*1.25;}
`;
  // How light it is in a room (room.js), at a place for a surface that faces n:
  // by day, and in the fourth from the lamps in it. The six sides lie one over
  // the other in the picture, the room's layers beside each other.
  S.VOL = `uniform sampler2D tVol;uniform vec3 uVolLo,uVolN,uVolC;
vec4 roomLight(vec3 p,vec3 n){
 vec3 q=clamp((p+n*uVolC*.6-uVolLo)/uVolC,vec3(.5),uVolN-.5),w=n*n;float z=q.z-.5,a=floor(z),b=min(a+1.,uVolN.z-1.);vec2 s=1./vec2(uVolN.x*uVolN.z,uVolN.y*7.);vec4 c=vec4(0);
 for(int i=0;i<3;i++){vec2 t=vec2(q.x,q.y+(float(i*2)+(n[i]<0.?1.:0.))*uVolN.y);c+=w[i]*mix(textureLod(tVol,vec2(t.x+a*uVolN.x,t.y)*s,0.),textureLod(tVol,vec2(t.x+b*uVolN.x,t.y)*s,0.),z-a);}
 return c;}
// Whether a place belongs to the room: under its six sides the picture tells.
bool ofRoom(vec3 p){vec3 g=(p-uVolLo)/uVolC;if(any(lessThan(g,vec3(0)))||any(greaterThanEqual(g,uVolN)))return false;ivec3 q=ivec3(g),n=ivec3(uVolN);return texelFetch(tVol,ivec2(q.x+q.z*n.x,q.y+6*n.y),0).r>.5;}
`;
  // A ray that is handed on from mirror to mirror.
  S.FOLLOW = `
#ifndef FAR
#define FAR 1.
#endif
#ifndef STEPS
#define STEPS 1800
#endif
uniform sampler2D tPts;uniform float uRowsP,uSpill;uniform int uDeep;
// How far off the first thing was that the last ray met, and how far to look.
float hitAt,reachAt=1e9;
vec4 pt(int v,int k){return texelFetch(tPts,ivec2(v&1023,(v>>10)+int(uRowsP)*k),0);}
// One of the small mirrors a rough surface is made of, as seen from V.
vec3 scatter(vec3 N,vec3 V,float r,vec2 u){float a=r*r;if(a<.0012)return N;
 vec3 T=normalize(cross(abs(N.y)<.99?vec3(0,1,0):vec3(1,0,0),N)),B=cross(N,T),v=normalize(vec3(a*dot(V,T),a*dot(V,B),max(dot(V,N),.02)));
 float p=2.*PI*u.x,z=(1.-u.y)*(1.+v.z)-v.z,s=sqrt(clamp(1.-z*z,0.,1.));vec3 h=vec3(s*cos(p),s*sin(p),z)+v;return normalize(T*h.x*a+B*h.y*a+N*max(h.z,1e-4));}
// What comes back along a ray: what it meets of the vehicle, handed on by
// mirrors, in the end the surroundings. \`own\`: light that lamps give. The way
// down the tree and the steps from mirror to mirror share one loop: two of
// them, one in the other, take a graphics card many seconds to get ready.
vec3 follow(vec3 p,vec3 d,float r,int deep,out vec3 own){
 vec3 k=vec3(1),c=vec3(0),tint=vec3(1),K=1./mix(d,vec3(1e-7),vec3(lessThan(abs(d),vec3(1e-7)))),O=p*K;own=vec3(0);hitAt=1e9;
 int stack[32];int top=0,at=0,hm=0;float ht=reachAt;vec2 hb=vec2(0);ivec3 hv=ivec3(0);bool got=false,back=false;
 for(int i=0;i<STEPS;i++){
  if(at>=0){
   vec4 a=leaf(at*4),b=leaf(at*4+1),e=leaf(at*4+2),f=leaf(at*4+3);
   vec3 l0=a.xyz*K-O,h0=vec3(a.w,b.xy)*K-O,l1=vec3(b.zw,e.x)*K-O,h1=e.yzw*K-O,m0=min(l0,h0),M0=max(l0,h0),m1=min(l1,h1),M1=max(l1,h1);
   float n0=max(max(m0.x,m0.y),max(m0.z,0.)),n1=max(max(m1.x,m1.y),max(m1.z,0.));
   bool in0=n0<=min(min(M0.x,M0.y),min(M0.z,ht)),in1=n1<=min(min(M1.x,M1.y),min(M1.z,ht));
   int c0=int(f.x),c1=int(f.y);
   if(in0&&in1){bool swap=n1<n0;at=swap?c1:c0;stack[top]=swap?c0:c1;top++;continue;}
   if(in0||in1){at=in0?c0:c1;continue;}
  }else{
   int q=-at-1,first=q>>2,n=(q&3)+1;
   for(int j=0;j<n;j++){
    int t=uTree.x+(first+j)*3;vec4 v=leaf(t),e1=leaf(t+1),e2=leaf(t+2);vec3 x=cross(d,e2.xyz);float det=dot(e1.xyz,x);
    float inv=1./det;vec3 s=p-v.xyz;float u=dot(s,x)*inv;vec3 y=cross(s,e1.xyz);float w=dot(d,y)*inv,z=dot(e2.xyz,y)*inv;
    if(abs(det)>1e-14&&u>=0.&&w>=0.&&u+w<=1.&&z>0.&&z<ht){
     int w0=floatBitsToInt(v.w),w1=floatBitsToInt(e1.w),w2=floatBitsToInt(e2.w),m=((w0>>23)&63)+((w1>>23)&63)*64;
     if(((w2>>23)&1)==1)tint*=leaf(uTree.y+m*4+2).rgb;
     else{got=true;ht=z;hb=vec2(u,w);hv=ivec3(w0,w1,w2)&8388607;hm=m;back=det<0.;}}
   }
  }
  if(top>0){top--;at=stack[top];continue;}
  // The end of this ray: outside, or at a place on the vehicle.
  k*=tint;if(!got)break;if(hitAt>1e8)hitAt=ht;
  p+=d*ht;int m=uTree.y+hm*4;vec4 a=leaf(m),b=leaf(m+1),q=leaf(m+3);
  vec3 w=vec3(1.-hb.x-hb.y,hb),n=vec3(0),alb=vec3(0),e=vec3(0);float along=0.;
  for(int j=0;j<3;j++){int v=hv[j];vec4 s=pt(v,0);n+=s.xyz*w[j];along+=s.w*w[j];alb+=pt(v,1).rgb*w[j];e+=((pt(v,2).rgb+pt(v,3).rgb*uSpill)*uAll.x+pt(v,4).rgb*uSpill*uAll.y)*w[j];}
  n=normalize(n);if(dot(n,d)>0.)n=-n;float nv=max(-dot(n,d),.001),f=pow(1.-nv,5.),far=back?.35:1.;
#ifdef HALL
  if(ofRoom(p+n*uVolC*.6)){vec4 v=roomLight(p,n);e=v.rgb*uVolD+v.a*uVolL.rgb;far=1.;}
#endif
  if(b.w>0.)own+=k*(b.w==3.||b.w==4.?b.rgb*uShow:glowNow(b.rgb,leaf(m+2),along,p.x))*mix(.62,1.15,nv*nv);
  c+=k*alb*e*((1.-a.w)/PI*far);
  vec3 F=mix(vec3(q.y),alb,a.w);F+=(max(vec3(1.-q.x),F)-F)*f;F=mix(F,vec3(1),(.04+.96*f)*q.z);
  k*=F;r=max(r,q.z>.5?q.w:q.x);d=reflect(d,n);p+=n*.0003;deep--;
  float most=max(k.r,max(k.g,k.b));if(deep<=0||most<.05){k*=deep<=0?.45:.7;break;}
  K=1./mix(d,vec3(1e-7),vec3(lessThan(abs(d),vec3(1e-7))));O=p*K;top=0;at=0;ht=1e9;got=false;tint=vec3(1);
 }
 return c+k*around(p,d,r)*FAR;}
`;
  // What a photo's rays start from (photo.js): a place and what kind it is, two
  // ways it faces, how much of the light it hands on in which way, what it shows
  // by itself, and the sun as it would be without a shadow.
  S.SET = `layout(location=0)out vec4 g0;layout(location=1)out vec4 g1;layout(location=2)out vec4 g2;layout(location=3)out vec4 g3;layout(location=4)out vec4 g4;layout(location=5)out vec4 g5;layout(location=6)out vec4 g6;vec4 o;
vec2 fold(vec3 n){n/=abs(n.x)+abs(n.y)+abs(n.z);return n.y>=0.?n.xz:(1.-abs(n.zx))*vec2(n.x>=0.?1.:-1.,n.z>=0.?1.:-1.);}
`;
  S.BITS = { NOISE, LIGHT, NEAR };
  S.carF = NOISE + DENT + LIGHT + '\n#ifdef WET\n' + BV.RAIN + 'uniform sampler2D tDetail;' + BV.RUNS + '\n#endif\n' + NEAR + '\n#if defined(HALL)||defined(TRACE)\n' + BV.TREE + '\n#endif\n#ifdef HALL\n' + S.VOL + `uniform vec4 uVolL;uniform vec3 uVolD;uniform float uReach;
#endif
`+ `
in vec3 vP,vNo,vW,vM,vR;in vec4 vU;in vec4 vE;flat in vec4 vQ;
mat3 turnOf(vec4 q){vec3 a=2.*q.xyz,x=q.xyz*a.x,y=q.xyz*a.y,z=q.xyz*a.z,w=q.w*a;return mat3(1.-y.y-z.z,x.y+w.z,x.z-w.y,x.y-w.z,1.-x.x-z.z,y.z+w.x,x.z+w.y,y.z-w.x,1.-x.x-y.y);}
#ifdef PHOTO
in vec3 vL;
` + S.SET + `
#else
out vec4 o;
#endif
uniform mat4 uAnim;` + SKIN + `
uniform sampler2D tNor,tGuide,tWear;
#ifndef WET
uniform sampler2D tDetail;
#endif

#ifdef HALL
#define tSlope tDetail
#define tPeel tDetail
#elif defined(TRACE)
#define tPeel tDetail
uniform sampler2D tSlope;uniform float uEps;
#else
uniform sampler2D tSlope,tPeel;
#endif
uniform vec4 uLevel,uMore,uPearl,uDome,uHouse,uLock,uInner,uAxle;uniform vec3 uPane,uFill[2],uCabLo,uCabHi;uniform int uMode;uniform float uSoft,uCheap,uPass,uIn,uShow,uLampK;uniform vec3 uWhite,uOutW;
#ifdef TRACE
` + S.FOLLOW + `
#endif
const float TILE=1./.62,DROPS=1./.19;
vec4 tri(sampler2D t,vec3 p,vec3 w){vec4 c=vec4(0);if(w.x>.02)c+=texture(t,p.zy,-1.)*w.x;if(w.y>.02)c+=texture(t,p.xz,-1.)*w.y;if(w.z>.02)c+=texture(t,p.xy,-1.)*w.z;return c;}
// Slopes as told by the three pictures, back in the car's own directions.
vec3 slope(vec4 x,vec4 y,vec4 z,vec3 w,bool drops){
 vec2 a=(drops?x.zw:x.xy)*2.-1.,b=(drops?y.zw:y.xy)*2.-1.,c=(drops?z.zw:z.xy)*2.-1.;
 return vec3(0,a.y,a.x)*w.x+vec3(b.x,0,b.y)*w.y+vec3(c.x,c.y,0)*w.z;}
vec3 lean(vec3 n,vec3 g){return normalize(n-(g-n*dot(g,n)));}
mat3 frame(vec3 n,vec3 p,vec2 t){vec3 a=dFdx(p),b=dFdy(p);vec2 c=dFdx(t),d=dFdy(t);vec3 e=cross(b,n),f=cross(n,a),T=e*c.x+f*d.x,B=e*c.y+f*d.y;
 float k=inversesqrt(max(max(dot(T,T),dot(B,B)),1e-20));return mat3(T*k,B*k,n);}
// Turned steel has fine grooves round its axle: across them (t) light is
// thrown far to both sides, along them hardly.
float ggxA(vec3 H,vec3 N,vec3 t,float at,float ab){float x=dot(H,t)/at,y=dot(H,cross(N,t))/ab,z=dot(H,N),d=x*x+y*y+z*z;return 1./(PI*at*ab*d*d);}
// What the cabin shows in the direction R: its own walls, and through the
// windows a little of what is outside.
vec3 within(vec3 R,vec3 E,vec3 M,float r,float open_){
 float m=length(M)+1e-5,l=max(dot(E,vec3(.2126,.7152,.0722)),1e-5),s=dot(M,R)/m;vec3 far=E/l*m*(1.3+3.*max(s,0.))/(4.*PI);
 vec3 near=mix(uInner.rgb,around(vW,R,r)*uPane,clamp(open_*1.6,0.,1.)*smoothstep(-.1,.7,s));return mix(near,far,smoothstep(.12,.5,r));}
#ifdef HALL
uniform samplerCube tProbe;uniform vec4 uProbe;
// What shines back in there: a picture taken from the eye, asked where the ray
// meets the walls, and for dull things how light it is to that side.
vec3 roomGlow(vec3 R,float r){vec4 v=roomLight(vW,R);vec3 soft=(v.rgb*uVolD+v.a*uVolL.rgb)/PI;if(uProbe.w<.5||r>.85)return soft;
 vec3 k=1./mix(R,vec3(1e-5),vec3(lessThan(abs(R),vec3(1e-5)))),t=max((uVolLo-vW)*k,(uVolLo+uVolN*uVolC-vW)*k),d=vW+R*max(min(t.x,min(t.y,t.z)),0.)-uProbe.xyz;
 return mix(textureLod(tProbe,d,uProbe.w*r*(1.7-.7*r)).rgb,soft,smoothstep(.45,.85,r));}
#endif
// One sheet of flakes: which way the one here leans, and how much of it shows.
vec4 flakeAt(vec2 p,int sheet,float lone){ivec2 c=ivec2(floor(p));vec3 r=rnd(ivec3(c,sheet));vec2 f=p-vec2(c)-.5-(r.xy-.5)*.42;
 float s=.27+.21*r.z,e=max(fwidth(p.x)+fwidth(p.y),.02);vec3 q=rnd(ivec3(c,sheet+57));
 float a=q.x*2.*PI,t=.27*sqrt(-log(1.-q.y*.97)*.32)*mix(.55,1.,lone);
 return vec4(cos(a)*t,sin(a)*t,smoothstep(s+e*.5,s-e*.5,max(abs(f.x*cos(a)+f.y*sin(a)),abs(f.y*cos(a)-f.x*sin(a)))),mix(1.,.55+2.0*q.z*q.z*q.z,lone));}


void main(){
#ifdef ROOM
 // A cabin whose tub reaches into the wheel house gives way to the turned wheel.
 {float s=vW.x>0.?1.:-1.;vec3 d=vW-vec3(s*uHouse.x,uHouse.yz);
  float a=(d.x*uLock.y-d.z*uLock.x)*s,b=d.x*uLock.x+d.z*uLock.y,r=length(vec2(d.y,b));
  if(r<uHouse.w&&a>(uLock.z+uLock.w)*.5&&a<uLock.w+.07)discard;}
#endif
 float sunk=-1.;
#ifdef WATER
 // Under the water line and seen through the water: how far the light went there.
 if(vW.y<uGround&&uEye.y>uGround){vec3 s=mix(uEye,vW,(uEye.y-uGround)/max(uEye.y-vW.y,1e-4));if(outside(s.xz))sunk=distance(s,vW)+uGround-vW.y;}
#endif
 float surf=uM[3].x;bool paint=surf==1.,metalS=surf==2.,plastic=surf==3.,glass=surf==4.,rubber=surf==5.;
 mat3 turn=mat3(uAnim)*turnOf(vQ);
 vec3 V=normalize(uEye-vW);
 vec3 n0=normalize(vNo);if(!gl_FrontFacing)n0=-n0;
 vec3 n=n0;
#ifndef WET
 if(uSoft>.5)for(int i=0;i<int(uDentN);i++){vec3 g,w;float h=dent(vP,i,g,w);if(h>0.)n=normalize(n-g*dot(w,n)/(1.+dot(w,g)));}
#endif
 vec3 nDent=n;
 // The material, as the file has it.
 vec4 base;float metal,rough,coat,coatR=uM[1].w;skin(base,metal,rough,coat);
 // Leaves and needles are cut out of their picture. In its small copies leaf and
 // gap run together: there as many points stay open as there are gaps.
 bool thin=uM[12].w>.5;
 if(uM[11].x>0.){vec2 q=setOf(uM[5].x)*uM[6].w*vec2(textureSize(tBase,0)),x=dFdx(q),y=dFdy(q);float lod=.5*log2(max(max(dot(x,x),dot(y,y)),1e-6)),dot_=exp2(ceil(log2(max(length(fwidth(vP)),1e-5))));
  if(base.a<mix(uM[11].x,.08+.84*rnd(ivec3(floor(vP/dot_))).x,smoothstep(.7,2.2,lod)))discard;}
 if(thin&&!gl_FrontFacing)base.rgb*=uM[11].yzw;
 vec3 nc=n;
 if(uM[5].z>.5&&uCheap<.5){vec3 t=texture(tNor,setOf(uM[5].z)*uM[8].y).xyz*2.-1.;t.xy*=uM[4].z;t.y=-t.y;n=normalize(frame(n,vP,setOf(uM[5].z))*t);}
 vec2 wuv=vU.xy*uM[3].w;
 vec3 guide=vec3(1,0,.35);if(uM[5].w>.5)guide=texture(tGuide,uM[5].w>1.5?vU.zw:wuv).rgb;
 vec4 map=surf>.5?texture(tWear,wuv):vec4(0);
 float f0=uM[4].x;vec3 emit=uM[2].rgb;if(uM[6].x>.5)emit*=texture(tEmi,setOf(uM[6].x)*uM[8].z).rgb;
 // 1 strips and bulbs, 3 screens, 4 what glows in the cabin, 5 projectors, 6 windows.
 float kind=uM[2].w;emit=kind==6.&&uIn>.5?emit*uLampK:kind==3.||kind==4.||uIn>.5?emit*uShow:glowNow(emit,uM[7],vU.x*uM[6].z,vP.x);
 vec3 F0=mix(vec3(f0),base.rgb,metal),diff=base.rgb*(1.-metal);
 // Of the cabin, or seen from in there. Black cloth and leather still give
 // back three parts in a hundred.
 bool in_=uIn>.5||(uInner.w>.5&&!glass&&(!gl_FrontFacing||(all(greaterThan(vP,uCabLo))&&all(lessThan(vP,uCabHi)))));
 if(in_)diff=sqrt(diff*diff+vec3(.027*.027)*(1.-metal));
 // So do rubber and black plastic out here, and rubber wears a bloom that
 // shows from the side.
 else if(rubber||plastic){float k=rubber?.024:.018;diff=sqrt(diff*diff+vec3(k*k)*(1.-metal));if(rubber&&uMode!=1)diff+=
#ifdef WET
 .020*(1.-uRain.x)*
#else
 .055*
#endif
 pow(1.-clamp(abs(dot(turn*n,V)),0.,1.),4.);}
 if(kind>0.&&kind!=3.&&kind!=6.&&uMode!=1){float facing=clamp(abs(dot(n,V)),0.,1.);
  if(kind==5.){diff=vec3(.006,.009,.014);F0=vec3(.20,.245,.32);rough=.12;metal=0.;emit*=mix(.35,1.7,facing*facing*facing);}
  // Off: milky white, or a deep red, never brighter than its cover lets it be.
  else{float m=max(base.r,max(base.g,base.b)),l=min(base.r,min(base.g,base.b));bool white=l>.35*m;
   diff=white?mix(base.rgb,vec3(m),.55)*min(1.,.62/m):base.rgb*min(1.,.34/m);rough=.28;emit*=mix(.62,1.15,facing*facing);}}
 float flakes=uM[3].y,clear=0.,cover=0.;
 vec3 T=vec3(0);
 if(glass&&uMode!=1){F0=vec3(f0);metal=0.;
  // Coloured glass lets its own colour through and swallows the others; dark
  // glass only takes light away.
  if(uM[6].y>.5){float m=max(base.r,max(base.g,base.b)),a=base.a,body=smoothstep(.06,.30,m);vec3 hue=max(base.rgb/max(m,1e-3),vec3(.004));
   T=pow(hue,vec3(a*mix(.70,2.2,body)))*(1.-a*(1.-pow(m,.4545)*body));
   // Seen from the side the way through it is longer.
   {float c=abs(dot(turn*n,V));T=pow(max(T,vec3(1e-4)),vec3(1./sqrt(1.-(1.-c*c)*.433)));}
   diff=base.rgb*a*mix(1.,.05,body*(1.-min(hue.r,min(hue.g,hue.b))))*mix(.05,1.,smoothstep(.45,.95,a));}
  else{T=base.rgb*uM[4].y;diff=vec3(0);}}
 // Which way the pictures of wear are laid on.
 vec3 tw=pow(abs(n0),vec3(6.));tw/=tw.x+tw.y+tw.z;
 vec3 tp=vP*TILE;
 // Lacquer is never quite flat.
 if(coat>.0&&paint&&uCheap<.5){
  vec3 q=vP*4.;vec2 a=texture(tPeel,q.zy).xy-.5,b=texture(tPeel,q.xz).xy-.5,c=texture(tPeel,q.xy).xy-.5;
  nc=lean(nc,(vec3(0,a.y,a.x)*tw.x+vec3(b.x,0,b.y)*tw.y+vec3(c.x,c.y,0)*tw.z)*.0048);}
 float occ=mix(1.,guide.r,uM[4].w);
 float wetMud=clamp(max(uMore.x,uLevel.w*.9),0.,1.);
 bool worn=surf>.5&&uMode!=1&&uCheap<.5;float water=uLevel.w;
#ifdef WET
 // Rain: what is porous soaks it up, on the rest it stands and runs.
 if(uRain.x>0.&&uMode==0&&!in_&&kind!=3.){
  vec3 G=normalize(turn*n0);float up=clamp(G.y,0.,1.),por=smoothstep(.42,.66,rough)*(1.-metal)*(1.-coat)*(glass?0.:1.),hi=.5,ex=1.;bool near_=uCheap<.5;vec4 z_=texture(tDetail,(up>.5?vW.xz:abs(n0.x)>abs(n0.z)?vP.zy:vP.xy)*.23);float pat=.55*z_.r+.45*z_.g;
  // What splashes up from the ground wets the foot of a wall.
  if(near_){if(uM[5].z>.5){hi=texture(tNor,setOf(uM[5].z)*uM[8].y).a;hi=hi>.996?.5:hi;}
   float foot=up<.5?smoothstep(.44,.08,abs(vW.y-uGround)+.24*(pat-.5)):0.;bool low=fract(ign(gl_FragCoord.xy+7.)+uSeed*.61803399)<foot;ex=rained(low?vW+G*.16:vW,low?vec3(0,1,0):G);}
  // High places of the relief are dry first, and some are later than others.
  float got=uRain.x*ex,dry=.55*pat+.22*hi,soak=smoothstep(dry,dry+.26,got*mix(.84,1.06,smoothstep(.15,.6,up))),s=soak*por;
  diff*=mix(vec3(1.),vec3(.44)/(1.-.56*min(diff,vec3(1.))),s);rough=mix(rough,.35,s);F0=mix(F0,vec3(.024),s);
  if(near_){
   float film=s*smoothstep(.50,.90,got)*mix(.16,1.,smoothstep(.55,.98,up)),pool=0.;
   if(up>.93&&por>.01)pool=pooled(vW.xz,.17*hi-.55*(1.-guide.r)*step(.5,uM[5].w),got)*smoothstep(.985,.998,up)*smoothstep(0.,.3,por);
   float c=max(pool,film*.85);if(c>.002){
    vec3 w=normalize(mix(normalize(mix(n,n0,.80)),n0,pool));if(up>.9)w=normalize(w+vec3(-1,0,-1)*ringed(vW.xz).xxy*max(pool,.30*film));
    nc=normalize(mix(nc,w,c));coat=mix(coat,.55,c);coatR=mix(coatR,mix(.115,.022,pool),c);n=normalize(mix(n,n0,pool*.6));F0*=1.-.85*c;diff*=1.-.20*pool;occ=mix(occ,1.,pool*.6);}
   // Drops, and lines that run down.
   float slick=(1.-por)*smoothstep(.04,.45,got);water=max(water,slick*mix(.80,.62,smoothstep(.3,.8,up)));
   if(slick>.01&&up<.5&&G.y>-.2){vec3 A=abs(n0.x)>abs(n0.z)?vec3(0,0,1):vec3(1,0,0);vec2 r=streams(vec2(dot(vP,A),vP.y),slick*(.35+.65*uRain.y));
    if(r.y>0.){A=normalize(A-n0*dot(A,n0));nc=normalize(nc+A*r.x*.95);coat=mix(coat,1.,r.y);coatR=mix(coatR,.02,r.y);n=normalize(n-A*r.x*.35);if(glass)T*=1.-.45*r.y*smoothstep(.2,1.,abs(r.x));}}
  }
 }
#endif
 if(worn){
  vec4 dt=tri(tDetail,tp,tw);
  float up=max(n0.y,0.);
  // Scratches: dull lacquer, then primer, then steel.
  float s=map.b*1.15+uLevel.z*(.34+guide.g*.95);
  if(s>.002&&(paint||metalS||plastic)){
   float far=tri(tDetail,tp*.29+.57,tw).b;dt.b=max(dt.b,far*1.10-.13*(1.-uLevel.z));
   // A drawn scratch cuts by itself, as deep as it was pressed.
   float x=max(dt.b-(1.-s),map.b*.56-.105+(dt.g-.5)*.07*step(.02,map.b));float dull=smoothstep(0.,.05,x);
   if(paint){float pr=smoothstep(.10,.15,x),st=smoothstep(.27,.33,x);
    coatR=mix(coatR,.38,dull*.85);diff=mix(diff,diff+vec3(.10),dull*(1.-pr)*.8);
    diff=mix(diff,vec3(.44,.43,.41),pr);F0=mix(F0,vec3(.04),pr);rough=mix(rough,.62,pr);metal=mix(metal,0.,pr);
    F0=mix(F0,vec3(.56,.57,.58),st);diff=mix(diff,vec3(0),st);rough=mix(rough,.35,st);
    coat*=1.-pr;flakes*=1.-pr;
   }else if(plastic){diff=mix(diff,diff*1.6+vec3(.09,.09,.088),dull*.8);rough=mix(rough,.7,dull);coat*=1.-dull*.8;}
   else{rough=mix(rough,.5,dull);F0=mix(F0,vec3(.60,.60,.60),smoothstep(.1,.3,x)*.6);coat*=1.-dull;}
  }
  // Dust lies on what faces up, and in what faces the wheels.
  float d=clamp(map.g+uLevel.y*(.35+.65*up),0.,1.);
  if(d>.002){float g=mix(dt.g,1.,.35)*(1.+.25*uLevel.y);d=clamp(d*g*1.12,0.,1.);d*=mix(1.,.72,uLevel.w);
   vec3 dc=vec3(.42,.36,.29)*mix(1.,.45,uLevel.w);
   diff=mix(diff,dc,d*.88);F0=mix(F0,vec3(.04),d);coat*=1.-.9*d;rough=mix(rough,.9,d);flakes*=1.-d;cover=max(cover,d*(glass?.62:.86));n=normalize(mix(n,nDent,d));}
  // Mud covers everything, clump by clump.
  float a=map.r+uLevel.x*(.2+1.5*guide.b);
  if(a>.002){
   float cl=dt.r;vec4 d2=tri(tDetail,tp*.37+.31,tw);cl=clamp(cl*.72+d2.r*.42-.07,0.,1.);
   float x=a-(1.-cl),m=smoothstep(0.,.07,x);
   if(m>0.){
    vec3 g=slope(texture(tSlope,tp.zy),texture(tSlope,tp.xz),texture(tSlope,tp.xy),tw,false);
    float thick=smoothstep(0.,.6,x);
    vec3 nm=lean(nDent,g*(1.1-.55*smoothstep(.5,1.,a))*1.25);
    float wet=wetMud;vec3 mc=mix(vec3(.275,.215,.155),vec3(.098,.073,.052),wet)*(.72+.5*dt.g)*(1.-.22*thick);
    diff=mix(diff,mc,m);F0=mix(F0,vec3(.035),m);rough=mix(rough,mix(.95,.35,wet*(.55+.45*dt.g)),m);n=normalize(mix(n,nm,m));nc=normalize(mix(nc,nm,m));
    coat*=1.-m;flakes*=1.-m;cover=max(cover,m);occ*=mix(1.,.82+.18*cl,m);}
  }
  // Water: a film over dirt, drops on lacquer and glass, the biggest 6 mm wide.
  if(water>.002){
   float w=water;
   if(!rubber){
    vec3 q=vP*DROPS+vec3(0.,uMore.w*2.5,0.);vec4 r=tri(tDetail,q,tw);w*=.76+.42*tri(tDetail,q*.13+.37,tw).r;
    // Those too small for a pixel only make the shine dull.
    float afar=smoothstep(9.,30.,max(length(dFdx(q)),length(dFdy(q)))*1024.),x=r.a-(1.-w);
    if(afar>0.){float k=afar*.42*w*(1.-cover);coat=mix(coat,1.,k);coatR=mix(coatR,.17,k);F0*=1.-.3*k;}
    if(x>0.&&r.a>.05&&afar<1.){
     vec3 g=slope(texture(tSlope,q.zy,-1.),texture(tSlope,q.xz,-1.),texture(tSlope,q.xy,-1.),tw,true);float d2=dot(g,g);
     // A drop grows from its middle as there is more water.
     float grow=clamp(x*7.,0.,1.),k=smoothstep(grow,grow*.80,d2)*(1.-cover)*(1.-afar);
     if(k>0.){vec3 t=(g-nDent*dot(g,nDent))/sqrt(max(grow,.05));float e=dot(t,t);
      vec3 nd=normalize(nDent*sqrt(max(1.-e*.80,.04))+t*.92);
      nc=normalize(mix(nc,nd,k));coat=mix(coat,1.,k);coatR=mix(coatR,.015,k);
      // Looked at through the drop, what lies under it leans the other way.
      n=normalize(mix(n,normalize(n-t*.34),k));diff*=mix(1.,1.10-.42*smoothstep(.55,1.,e),k);F0*=mix(1.,1.10-.42*smoothstep(.55,1.,e),k);}
    }
   }
   coat=max(coat,cover*w*.7);coatR=mix(coatR,.18,cover*w);diff*=1.-.25*w*(rubber?1.:0.);
  }
 }
 vec3 N=normalize(turn*n),Nc=normalize(turn*nc),Ng=normalize(turn*n0);
 float open_=clamp(vE.a,0.,1.);float ao=min(min(open_*1.06,1.),occ);
 if(uMode==1){emit=vec3(0);diff=vec3(glass?.20:.40);F0=vec3(.04);rough=.52;coat=0.;flakes=0.;emit=vec3(0);N=normalize(turn*nDent);cover=1.;}
 if(uMode>=4){
  vec3 c=vec3(0);float lit=.55+.45*max(dot(Ng,normalize(vec3(.35,.8,.45))),0.);
  if(uMode==4)c=pow(normalize(turn*nDent)*.5+.5,vec3(2.2));
  else if(uMode==5){vec2 t=wuv*32.;vec2 g=floor(t);float k=mod(g.x+g.y,2.);vec2 b=floor(wuv*8.);vec3 h=rnd(ivec3(ivec2(b),3));
   c=mix(vec3(.05),.25+.75*h,k*.75+.25);vec2 l=abs(fract(wuv*8.+.5)-.5)/fwidth(wuv*8.);c=mix(vec3(1),c,smoothstep(.6,1.6,min(l.x,l.y)));if(surf<.5)c=vec3(.03);c*=lit;}
  else if(uMode==6)c=vec3(pow(ao,1.4));
  else if(uMode==7)c=surf<.5?vec3(.02):mix(vec3(.035)*lit*2.,vec3(.05,1.,.32),smoothstep(.05,.8,guide.g));
  else if(uMode==8)c=surf<.5?vec3(.02):mix(vec3(.05)*lit*2.,mix(vec3(.30,.15,.05),vec3(1.,.62,.22),guide.b),smoothstep(.0,.5,guide.b));
  else if(uMode==9)c=surf<.5?vec3(.02):vec3(.035)*lit*2.+vec3(map.r,map.g,map.b)*.95+vec3(.8,.1,.9)*map.a*.7;
  else if(uMode==10){vec3 R=reflect(-V,Ng);float z=atan(R.y,length(R.xz))*13.;float w=max(fwidth(z),1e-3);
   c=mix(vec3(.02),vec3(.92),smoothstep(-w,w,sin(z)*.32));if(rubber||surf<.5)c=vec3(.03)*lit;}
  o=vec4(c,1.);return;}

#ifdef WATER
 if(sunk>=0.){coat=0.;flakes=0.;F0*=.12;}
 // Just over the line the hull is wet.
 else if(!glass&&uMode==0){float b=(vW.y-uGround)/(.06*sqrt(uBig))+1.1*(vn(vec3(vW.xz*3./sqrt(uBig),2.))-.5)+.4*(vn(vec3(vW.xz*13./sqrt(uBig),7.))-.5);if(b<1.&&vW.y>uGround){float k=smoothstep(1.,.35,b);diff*=1.-.28*k;rough=mix(rough,.12,k);}}
#endif
 // ---- light
 float nv=clamp(abs(dot(N,V)),1e-3,1.),ncv=clamp(abs(dot(Nc,V)),1e-3,1.);
 rough=clamp(rough,.03,1.);coatR=clamp(coatR,.015,1.);
 // Its corners are dark, but never black.
 vec3 e0=vE.rgb,r0=vR;if(in_){e0=sqrt(e0*e0+uFill[0]*uFill[0]);r0=sqrt(r0*r0+uFill[1]*uFill[1]);}
#ifdef PHOTO
 // Rays bring the light, but where one sits it is taken as worked out before,
 // and a ray only tells what is near. Lamps shine as they do in every picture.
 bool sit=in_&&uInner.w>.5;if(!sit)e0=vL;
#endif
 vec3 E=e0*min(1.,occ/max(open_,.05));
 // Light has a side it comes from: slopes that face it get more.
#ifdef PHOTO
 if(sit)
#endif
 {float a=max(dot(vM,n0),1e-5),b=max(dot(vM,n),0.);E*=clamp((b+.05*a)/(a*1.05),.2,2.4);}
 vec3 M=vM;if(uDome.w>0.){vec3 l=normalize(uDome.xyz-vP),e=r0*uDome.w;E+=e*clamp((max(dot(l,n),0.)+.12)/(max(dot(l,n0),0.)+.12),.3,2.2)*occ;M+=l*dot(e,vec3(.2126,.7152,.0722));}M=turn*M;
 if(in_&&uIn<.5&&!gl_FrontFacing){E=uInner.rgb*31.4*(.8+.35*N.y);M=vec3(0.,dot(E,vec3(.25)),0.);open_=.1;}
#ifdef HALL
 // A room to stand in: its light is asked of the places round here. What is
 // near and in the way takes some: a ray to one side tells, another each time.
 bool hall=all(greaterThan(vW,uVolLo-.4))&&all(lessThan(vW,uVolLo+uVolN*uVolC+.4))&&(in_||ofRoom(vW+Ng*uVolC*.6));
 if(hall){vec4 v=roomLight(vW,N);E=v.rgb*uVolD+v.a*uVolL.rgb;open_=1.;
#ifdef PHOTO
  sit=true;}
#else
  if(uSeed>.5&&uMode!=1){vec2 u=fract(rnd(ivec3(ivec2(gl_FragCoord.xy),5)).xy+uSeed*vec2(.7548777,.5698403));float r=sqrt(u.x),a=2.*PI*u.y;vec3 t=normalize(cross(abs(N.y)<.9?vec3(0,1,0):vec3(1,0,0),N)),b=cross(N,t),d=normalize(t*r*cos(a)+b*r*sin(a)+N*sqrt(1.-u.x));
   Hit h;vec3 c;if(dot(d,Ng)>0.&&meet(vW+Ng*.004,d,uReach,false,h,c)){float k=h.t/uReach;E*=mix(.28,1.,k*k);}}}
#endif
#else
 const bool hall=false;
#endif
 float seen=0.;vec3 L=uSun;float nl=dot(N,L),ng=dot(Ng,L);
 if(uSunS[0].w>0.&&(ng>0.||nl>0.||thin))seen=thin?sunSeen(vW,ng>0.?Ng:-Ng):sunSeen(vW,Ng)*smoothstep(-.02,.06,ng)*(in_?uPane.g:1.);
 float cf=(.04+.96*pow(1.-ncv,5.))*coat;
 float so=openTo(nv,ao,rough),sc=openTo(ncv,ao,coatR);
 // What reflects below the horizon of the smooth surface is not there.
#ifdef PHOTO
 // Kept apart: what rays have to be asked for (\`wd\` from all sides, \`wb\` in the
 // mirror of the surface, \`wc\` in that of its lacquer), and the sun.
 #define SUM sun
 #define SEEN cut
 float cut=uSunS[0].w>0.?smoothstep(0.,.05,ng):0.,kept=0.,wc=0.;vec3 col=diff*E/PI,wd=diff,wb=vec3(0),sun=diff*uSunC*max(nl,0.)*cut/PI;if(sit){wd=col;col=vec3(0);}
#else
 #define SUM col
 #define SEEN seen
 vec3 col=diff*(E+uSunC*max(nl,0.)*seen)/PI;
#endif
 // A leaf lets a part of the light through that falls on its other side.
 if(thin&&uMode!=1){
#ifdef PHOTO
  wd+=uM[12].rgb*.8;sun+=uM[12].rgb*uSunC*max(-nl,0.)/PI;cut=1.;
#else
  col+=uM[12].rgb*(E*.8+uSunC*max(-nl,0.)*seen)/PI;
#endif
 }
 vec3 R=reflect(-V,N);vec2 ab=dfg(nv,rough);vec3 spec=F0*ab.x+ab.y;
#ifdef HALL
 #define INSIDE(R,r) (hall?roomGlow(R,r):within(R,E,M,r,open_))
 #define INNER(R,r) roomGlow(R,r)
 bool among=hall&&all(greaterThan(vW,uVolLo+.35))&&all(lessThan(vW,uVolLo+uVolN*uVolC-.35));
#else
 #define INSIDE(R,r) within(R,E,M,r,open_)
 #define INNER(R,r) uInner.rgb
#endif
#ifdef PHOTO
 vec3 lobe=vec3(0);
#else
 vec3 lobe=in_||hall?INSIDE(R,rough)*(hall&&kind==3.?.5:1.):around(vW,normalize(mix(R,N,rough*rough*.5)),rough);
 // A driving mirror shows the road behind, not the room it hangs in.
 if(in_&&rough<.03&&F0.g>.85)lobe=around(vW,R,rough)*uPane;
#endif
 if(in_||hall)so=1.;
 vec3 H=normalize(L+V);
 bool turned=uAxle.w>.5&&abs(n0.x)>.7&&cover<.5&&uMode==0;vec3 across=vec3(1,0,0);
 // It looks out between the spokes: more light gets there than the corners tell.
 if(turned){so=max(so,.60);vec3 r=vP-uAxle.xyz;r.x=0.;across=turn*normalize(r+vec3(0,1e-5,0));across=normalize(across-N*dot(across,N));
  if(uCheap<.5){lobe=vec3(0);float j=fract(ign(gl_FragCoord.xy)+uSeed*.61803399);for(int i=0;i<6;i++){float u=((float(i)+j)/6.*2.-1.)*.985,s=.20*u/sqrt(1.-u*u);vec3 q=reflect(-V,normalize(N+across*s));q=dot(q,N)<.02?normalize(q+N*(.02-dot(q,N))):q;lobe+=around(vW,q,.17);}lobe/=6.;}
#ifdef PHOTO
  kept=1.;
#endif
 }
 // Flakes: small mirrors under the lacquer, each leaning its own way.
 if(flakes>.01&&paint&&uCheap<.5){
  vec3 an=abs(n0);vec2 p=an.x>an.y&&an.x>an.z?vP.zy:an.y>an.z?vP.xz:vP.xy;int sh=an.x>an.y&&an.x>an.z?11:an.y>an.z?23:37;
  vec3 ta=an.x>an.y&&an.x>an.z?vec3(0,0,1):vec3(1,0,0),tb=an.y>max(an.x,an.z)?vec3(0,0,1):vec3(0,1,0);
  float cell=uM[3].z,px=max(length(dFdx(p)),length(dFdy(p)))/cell,lod=max(0.,log2(max(px,1e-4)*1.25)),l0=floor(lod),lt=lod-l0;
  vec3 vi=refract(-V,Nc,1./1.5),sum=vec3(0);float w=0.;
  for(int k=0;k<2;k++){
   float l=l0+float(k),part=k==0?1.-lt:lt,much=exp2(-l*.62)*part,lone=exp2(-l*.9);if(much<.02)continue;
   for(int j=0;j<2;j++){
    vec4 f=flakeAt(p/(cell*exp2(l))+float(j)*vec2(.37,.71)+l*7.3,sh+int(l)*131+j*17,lone);if(f.z<.02)continue;
    vec3 nf=normalize(turn*normalize(n+ta*f.x+tb*f.y));vec3 ri=reflect(vi,nf),ro=refract(ri,-Nc,1.5);
    if(dot(ro,ro)<.5)continue;
    vec3 c=around(vW,ro,mix(.30,.10,lone));if(seen>0.)c+=uSunC*seen*pow(max(dot(ro,L),0.),420.)*14.;
    float g=f.z*much*.62;sum+=c*g*f.w;w+=g;}
  }
  w=min(w,.92)*flakes;if(w>.0)lobe=mix(lobe,sum/max(w/flakes,1e-3),w);
#ifdef PHOTO
  kept=w;
#endif
 }
 float byLamp=lampNear(vP)*(1.-smoothstep(.36,.52,coat>.3?coatR:rough))*(1.-cover);if(kind>0.||in_||hall)byLamp=0.;
#ifdef PHOTO
 byLamp=0.;
#endif
 if(coat<=.3)lobe*=1.-byLamp;
 // Pearl: the colour moves with the angle.
 if(uPearl.w>.0&&paint){float k=pow(1.-nv,1.6);spec=mix(spec,spec*.35+uPearl.rgb*dot(spec,vec3(.4)),k*uPearl.w*(1.-cover));}
 col+=lobe*spec*so*(1.+F0*(1./max(ab.x+ab.y,.2)-1.)*.6);
#ifdef PHOTO
 wb=spec*(1.+F0*(1./max(ab.x+ab.y,.2)-1.)*.6)*(1.-kept);
#endif
 if(SEEN>0.&&nl>0.){float a=rough*rough;a*=a;float nh=max(dot(N,H),0.),vh=max(dot(V,H),0.);
  SUM+=uSunC*SEEN*nl*(F0+(1.-F0)*pow(1.-vh,5.))*(turned?ggxA(H,N,across,.20,.03):ggx(nh,max(a,2e-4)))*smith(nv,nl,a);}
 col+=emit;
 if(coat>.001){
  float through=(1.-cf)*(1.-.09*coat);col*=through;
#ifdef PHOTO
  sun*=through;wd*=through;wb*=through;
#endif
  vec3 Rc=reflect(-V,Nc);vec2 cb=dfg(ncv,coatR);
#ifdef PHOTO
  wc=(.04*cb.x+cb.y)*coat;
#else
  col+=(in_||hall?INSIDE(Rc,coatR):around(vW,Rc,coatR)*sc)*(.04*cb.x+cb.y)*coat*(coat>.3?1.-byLamp:1.);
#endif
  float cl=dot(Nc,L);if(SEEN>0.&&cl>0.){float a=max(coatR*coatR,.0022);a*=a;float nh=max(dot(Nc,H),0.),vh=max(dot(V,H),0.);
   SUM+=min(uSunC*SEEN*cl*(.04+.96*pow(1.-vh,5.))*ggx(nh,max(a,1e-5))*smith(ncv,cl,a)*coat,vec3(60.));}
 }
 if(glass&&uMode!=1){
  float F=f0+(1.-f0)*pow(1.-nv,5.);F=2.*F/(1.+F);
  // What the lens of a projector shows, the pass for the lamps draws.
  if(uPass<1.5&&cover<.5){vec4 f;vec3 c;if(domeAt(vP,c,f)>=0){o=vec4(0,0,0,1);return;}}
  if(uPass<1.5){o=vec4(T*(1.-F)*(1.-cover),1.);return;}
  // Light it gives back; what lies on it is lit like anything else.
  // From the inside a window shows the cabin, faintly.
#ifdef HALL
  // What stands in the hall shows the hall.
  vec3 r=among?INNER(R,rough)*uWhite*F*(1.-cover):
#else
  vec3 r=
#endif
   (uInner.w>0.&&dot(R,uDome.xyz-vW)>0.?mix(around(vW,R,rough)*so,INNER(R,rough)*uWhite,uInner.w):around(vW,R,rough)*so)*F*(1.-cover);
#ifdef TRACE
  if(uInner.w<.5&&cover<.98){vec3 own;r=follow((uSoft>.5?(uAnim*vec4(vP,1.)).xyz:vW)+Ng*uEps,R,max(rough*.4,.008),4,own);r=(r+own)*F*(1.-cover);}
#endif
  if(seen>0.&&nl>0.){float a=max(rough*rough,.003);a*=a;r+=min(uSunC*seen*nl*F*ggx(max(dot(N,H),0.),a)*smith(nv,nl,a),vec3(60.))*(1.-cover);}
  o=vec4(r+diff*(E+uSunC*max(nl,0.)*seen)/PI,0.);return;}
#ifdef WATER
 if(sunk>=0.){vec3 k=exp(-uSea*sunk);col=col*k+deep(vW.xz)*(1.-k);emit*=k.r;
#ifdef PHOTO
  sun*=k;wd*=k;wb*=k;wc*=k.g;
#endif
 }
#endif
 // In the cabin the eye has got used to the light there.
 if(in_)col=emit+max(col-emit,0.)*uWhite;
#ifdef HALL
 else if(!hall)col=emit+max(col-emit,0.)*uOutW;
#else
 else col=emit+max(col-emit,0.)*uOutW;
#endif
 // Alpha: the light a place gives by itself. Only that spreads a glow, and
 // windows and position lights hardly do.
 if(uM[7].w<0.)emit*=-uM[7].w;
#ifdef PHOTO
 {vec3 k=in_?uWhite:hall?vec3(1):uOutW,f=normalize(cross(dFdx(vW),dFdy(vW)));if(dot(f,V)<0.)f=-f;if(!(dot(f,Ng)>.3))f=Ng;vec2 e=fold(f);
  // Rays start where the undented vehicle has the place: that is what they meet.
  g0=vec4(uSoft>.5?(uAnim*vec4(vP,1.)).xyz:vW,sit?2.:1.);g1=vec4(N,rough);g2=vec4(Nc,coatR);g3=vec4(max(wd,0.)*k,wc*dot(k,vec3(.3333)));g4=vec4(max(wb,0.)*k,e.x);g5=vec4(max(col,0.),max(emit.r,max(emit.g,emit.b)));g6=vec4(max(sun,0.)*k,e.y);}
#endif
 o=vec4(max(col,0.),max(emit.r,max(emit.g,emit.b)));}`;


  // The lamps once more, with rays: every facet shows what it really mirrors,
  // and a projector's lens what lies behind it. Added to the picture.
  S.sparkF = NOISE + LIGHT + NEAR + BV.TREE + `uniform vec4 uMore;uniform float uShow;` + S.FOLLOW + `
in vec3 vP,vNo,vW,vM,vR;in vec4 vU;in vec4 vE;out vec4 o;
uniform mat4 uAnim;uniform sampler2D tWear;uniform vec4 uLevel;uniform float uGlass;` + SKIN + `
void main(){
 vec3 V=normalize(uEye-vW),n0=normalize(vNo);if(!gl_FrontFacing)n0=-n0;vec3 N=normalize(mat3(uAnim)*n0),p,d,k,own=vec3(0),c;float r;vec3 u=rnd(ivec3(ivec2(gl_FragCoord.xy),int(uSeed)*7+3));
 vec4 map=uM[3].x>.5?texture(tWear,vU.xy*uM[3].w):vec4(0);float clean=uM[3].x>.5?1.-clamp(map.r*1.6+map.g+uLevel.x*.9+uLevel.y*.55,0.,1.):1.,into=0.;
 if(uGlass>.5){
  // Thick glass bends what is behind it: in at the dome, out at its flat back.
  vec4 f;vec3 a;if(domeAt(vP,a,f)<0)discard;float x=dot(a,f.xyz);vec3 e=refract(-V,N,1./1.586);float down=-dot(e,f.xyz);if(down<.05)discard;
  p=vW+e*max((x+f.w*.23)/down,0.);vec3 q=p-vW+a;q-=f.xyz*dot(q,f.xyz);d=refract(e,f.xyz,1.586);if(dot(q,q)>f.w*f.w||dot(d,d)<.5)discard;
  p-=f.xyz*.0003;r=.02;float F=.0515+.9485*pow(1.-clamp(dot(N,V),0.,1.),5.);k=vec3(.93*(1.-F))*clean;
  into=pow(max(dot(V,normalize(vec3(f.x*.12,-.01,1.))),0.),40.)*uMore.y;
 }else{
  float near=lampNear(vP);if(near<=0.||uM[2].w>0.)discard;
  vec4 b;float metal,rough,coat;skin(b,metal,rough,coat);
  float nv=clamp(abs(dot(N,V)),1e-3,1.);
  if(coat>.3){r=clamp(uM[1].w,.015,1.);vec2 cb=dfg(nv,r);k=vec3((.04*cb.x+cb.y)*coat);}
  else{r=clamp(rough,.03,1.);vec3 F0=mix(vec3(uM[4].x),b.rgb,metal);vec2 ab=dfg(nv,r);k=(F0*ab.x+ab.y)*(1.+F0*(1./max(ab.x+ab.y,.2)-1.)*.6);}
  k*=near*(1.-smoothstep(.36,.52,r))*clean;if(max(k.r,max(k.g,k.b))<.003)discard;
  vec3 h=uSeed>.5?scatter(N,V,r,u.xy):N;d=reflect(-V,h);if(dot(d,N)<=0.)d=reflect(d,N);p=vW+N*.0003;if(uSeed>.5)r*=.4;
 }
 c=follow(p,d,r,uDeep,own);if(into>0.)own=own*.55+vec3(1.,.985,.95)*into*26.;
 o=vec4((c+own)*k,max(own.r,max(own.g,own.b))*max(k.r,max(k.g,k.b)));}`;

  // ---- the floor and what stands behind the car
  S.floorV = `uniform mat4 uVP;uniform float uBig,uGround;out vec3 vW;void main(){vec2 p=vec2(gl_VertexID==1||gl_VertexID==2||gl_VertexID==4?1.:-1.,gl_VertexID==2||gl_VertexID==4||gl_VertexID==5?1.:-1.);vW=vec3(p.x*400.*uBig,uGround,p.y*400.*uBig);gl_Position=uVP*vec4(vW,1.);}`;
  S.skyV = `uniform mat4 uInv;out vec3 vD;void main(){vec2 p=vec2(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.);vec4 a=uInv*vec4(p,1.,1.),b=uInv*vec4(p,-1.,1.);vD=a.xyz/a.w-b.xyz/b.w;gl_Position=vec4(p,1.,1.);}`;
  const BACK = `
// Behind the car: studios have a smooth backdrop, outdoors is a little out of
// focus. Trees and halls stand some 100 m away, so what one sees of them moves
// with the eye.
uniform vec3 uBackA,uBackB,uBackC;uniform vec4 uGlow;uniform samplerCube tCube;uniform float uOff,uShore;
// How soft. Behind a building nothing is out of focus.
#ifdef LAND
#define SOFT .0008
#else
#define SOFT (ENV<4?.0030:.0068)
#endif
vec3 behind(vec3 d,vec3 eye,float low,float big){
#if ENV<2
 float y=d.y;vec3 c=mix(uBackA,uBackB,smoothstep(.0,.42,y));c=mix(c,uBackC,smoothstep(-.02,-.35,y));
 vec3 e=normalize(d)-uGlow.xyz;e.y*=1.5;return c*(1.+uGlow.w*exp(-dot(e,e)*13.));
#else
#if ENV<4
 {float D=100.*uShore*big;vec3 p=(eye-vec3(0,low+1.2*big,0))/D,w=d/max(length(d.xz),.04);float b=dot(p.xz,w.xz),k=dot(w.xz,w.xz);d=normalize(p+w*max((-b+sqrt(max(b*b+k*(1.-dot(p.xz,p.xz)),0.)))/max(k,1e-4),0.));}
#endif
 vec3 u=normalize(cross(vec3(0,1,0),d)),w=cross(d,u),c=vec3(0);float a=fract(ign(gl_FragCoord.xy)+uOff*.61803399)*2.*PI;
 for(int i=0;i<12;i++){vec2 o=vogel(i,12.,a)*SOFT;c+=textureLod(tCube,d+u*o.x+w*o.y,0.).rgb;}
 return c/12.;
#endif
}`;
  S.skyF = NOISE + BACK + `in vec3 vD;out vec4 o;uniform vec3 uSun,uSunC,uEye,uOutW;uniform float uBig,uGround;
void main(){vec3 d=normalize(vD);vec3 c=behind(d,uEye,uGround,uBig);
#if ENV==2
 // The sun itself, where neither a cloud nor a tree is before it.
 float s=dot(d,uSun);if(s>.9999)c+=uSunC*smoothstep(.999984,.999992,s)*300.*smoothstep(.6,2.2,textureLod(tCube,uSun,0.).r/max(uSunC.r,1e-3));
#endif
 float m=max(c.r,max(c.g,c.b));c*=uOutW;
#if ENV==4
 o=vec4(c,m*smoothstep(1.5,5.,m));
#else
 o=vec4(c,ENV==2?max(m-uSunC.r*2.,0.)*.02:0.);
#endif
}`;
  // Right where a tyre meets the ground a thin line stays dark: its shoulder
  // hangs over it, and before and behind it the gap is narrow.
  const STANDS = `uniform vec4 uTyre[12],uTyreD[12];
float stands(vec2 p){float k=1.;for(int i=0;i<12;i++){vec4 a=uTyre[i],d=uTyreD[i];if(a.w<=0.)break;vec2 q=p-a.xy;float u=max(abs(dot(q,d.xy))-a.w,0.),v=max(abs(q.x*d.y-q.y*d.x)-a.z,0.),h=u*u/(2.*d.z);
  k*=1.-.88*exp(-v*v/(d.w*d.w*(1.+h/d.w*3.)))*exp(-h/(d.w*.8));}return k;}
`;
  S.floorF = NOISE + LIGHT + '\n#ifdef WET\n' + BV.RAIN + '\n#endif\n' + S.THROWN + BACK + TURF + STANDS + `uniform vec3 uOutW;
in vec3 vW;
#ifdef PHOTO
` + S.SET + `
#else
out vec4 o;
#endif
uniform sampler2D tMirror,tDetail,tShineF,tShineG;uniform vec4 uGloss;uniform vec2 uView;uniform vec4 uHead[4],uHeadD[4];uniform float uFlat,uMirrorOn,uPool,uSpill;uniform vec4 uRide;uniform vec2 uUvM;
#ifdef WATER
uniform sampler2D tWaves;uniform mat4 uVP;uniform vec3 uBoxLo,uBoxHi;uniform float uPix,uTide;
// One size of small waves: their slope here, and how much it differs within
// a pixel, which makes the mirror duller.
// The picture repeats: which part of it one sees changes from place to place.
void lay(vec2 p,float tile,float much,float turn,vec2 go,inout vec2 s,inout float v){float c=cos(turn),d=sin(turn);vec2 q=vec2(c*p.x-d*p.y,d*p.x+c*p.y)/tile,x=dFdx(q),y=dFdy(q);float k=vn(vec3(q*.55,tile))*7.,i=floor(k),f=smoothstep(.25,.75,k-i);q+=go*uTide;
 vec4 t=mix(textureGrad(tWaves,q+.37*vec2(i*1.7,i*i*.61),x,y),textureGrad(tWaves,q+.37*vec2((i+1.)*1.7,(i+1.)*(i+1.)*.61),x,y),f);
 s+=vec2(c*t.x+d*t.y,c*t.y-d*t.x)*much;v+=max(t.z-dot(t.xy,t.xy),0.)*much*much;}
// How far a ray goes until it meets the box round the vehicle.
float reach(vec3 o,vec3 d){vec3 k=1./mix(d,vec3(1e-6),vec3(lessThan(abs(d),vec3(1e-6)))),a=(uBoxLo-o)*k,b=(uBoxHi-o)*k,m=min(a,b),M=max(a,b);float n=max(max(max(m.x,m.y),m.z),0.),f=min(min(M.x,M.y),M.z);return f>n?n+.12*(f-n):-1.;}
void main(){
 if(!outside(vW.xz))discard;
 vec3 V=normalize(uEye-vW);float far=length(vW.xz)/uBig;vec2 s=vec2(0);float var=0.,gust=mix(.40,1.30,smoothstep(.25,.75,texture(tWaves,vW.xz/(46.*sqrt(uBig))+.3).w));
 lay(vW.xz,.71,.020,.3,vec2(.21,.05),s,var);lay(vW.xz,2.3,.030,1.1,vec2(.10,.03),s,var);lay(vW.xz,8.1,.034,-.5,vec2(.05,.02),s,var);lay(vW.xz,31.,.028,.2,vec2(.023,-.01),s,var);lay(vW.xz,137.,.018,-.9,vec2(.010,.004),s,var);
 s*=gust;var*=gust*gust;float dev=sqrt(var*.5),a=fract(ign(gl_FragCoord.xy)+uSeed*.61803399)*2.*PI,T=0.;vec3 c=vec3(0);
 for(int i=0;i<8;i++){
  float r=sqrt(-2.*log(1.-(float(i)+.5)/8.)),t=float(i)*2.39996323+a;vec2 q=s+dev*r*vec2(cos(t),sin(t));
  vec3 n=normalize(vec3(-q.x,1.,-q.y));float nv=dot(n,V);if(nv<.02){n=normalize(n+V*(.02-nv));nv=.02;}
  vec3 R=reflect(-V,n);R.y=max(abs(R.y),.031);R=normalize(R);float F=.02+.98*pow(1.-nv,5.),l=reach(vW,R);vec4 m=vec4(0);
  if(uMirrorOn>.5&&l>=0.){vec3 h=vW+R*l;vec4 p=uVP*vec4(h.x,2.*uGround-h.y,h.z,1.);float px=2.*dev*l*uPix/max(p.w,1e-3);if(p.w>0.)m=textureLod(tMirror,clamp((p.xy/p.w*.5+.5)*uUvM,vec2(0),uUvM),clamp(log2(max(px*.6,1.)),0.,5.));}
  c+=F*(m.rgb+(1.-min(m.a,1.))*around(vW,R,min(.3,dev*1.1)));T+=1.-F;}
 c/=8.;T/=8.;
 // The sun on the waves.
 if(uSun.y>0.&&uSunS[0].w>0.){vec3 H=normalize(uSun+V);if(H.y>.05){vec2 d=-H.xz/H.y-s;float v=var+.0012,vh=max(dot(V,H),0.);c+=uAll.x*uSunC*sunSeen(vW,vec3(0,1,0))*(.02+.98*pow(1.-vh,5.))*exp(-dot(d,d)/v)/(PI*v)/(4.*max(V.y,.05)*pow(H.y,4.));}}
#if ENV<2
 float k=smoothstep(uFlat*.45,uFlat,far);vec3 b=behind(-V,uEye,uGround,uBig)*uAll.x;
#elif ENV<4
 float k=smoothstep(72.,100.,far/uShore);vec3 b=behind(-V,uEye,uGround,uBig)*uAll.x;
#else
 float k=1.-exp(-pow(far/uFlat,1.6));vec3 b=behind(normalize(vec3(-V.x,.002,-V.z)),uEye,uGround,uBig)*uAll.x;
#endif
 o=vec4(mix(c,b,k)*uOutW,T*(1.-k));}
#elif ENV>=2
uniform sampler2D tStones,tMacro;uniform float uWet;
// The ground runs past while driving, blurred along the way, and turns under
// what turns on its tracks. (Where the vehicle is on it, how far it goes in a
// picture, and which way it looks.)
#define HEAD mat2(cos(uRide.w),-sin(uRide.w),sin(uRide.w),cos(uRide.w))
vec4 way(sampler2D t,vec2 p,float k,vec2 off){p=HEAD*p;vec2 a=dFdx(p)*k,b=dFdy(p)*k,r=HEAD*vec2(0,uRide.z*k);return textureGrad(t,(p+uRide.xy)*k+off,a+r*.5,b+r*.5);}
// A painted line: how much of a pixel it covers.
float line(float x,float half_){float k=max(fwidth(x),.004);return clamp((half_-abs(x))/k+.5,0.,1.)*min(1.,2.*half_/k);}
#ifdef LAND
#define SIDE side
uniform sampler2D tTurf;uniform vec4 uYard,uYardK;
// A picture that repeats: which part of it one sees changes from place to place.
vec4 many(sampler2D t,vec2 q,vec2 x,vec2 y,float k){float i=floor(k),f=smoothstep(.3,.7,k-i);return mix(textureGrad(t,q+.37*vec2(i*1.7,i*i*.61),x,y),textureGrad(t,q+.37*vec2((i+1.)*1.7,(i+1.)*(i+1.)*.61),x,y),f);}
// How far outside the yard round the building a place is.
float yard(vec2 p){vec2 q=abs(p-uYard.xy)-uYard.zw+uYardK.y;return length(max(q,0.))+min(max(q.x,q.y),0.)-uYardK.y;}
#else
#define SIDE beside(p/uBig)
#endif
void main(){
 vec3 V=normalize(uEye-vW);float far=length(vW.xz)/uBig,grain=1./max(1.,uBig*.4);vec4 e=floorAt(vW.xz,0.);e.rgb*=stands(vW.xz);
#ifdef PHOTO
 // Light as if nothing stood here; rays then tell what the vehicle takes and gives.
 #define SUM sun
 float seen=1.,lit=1.;e=vec4(uFloorE0,1.);
#else
 #define SUM c
 float seen=sunSeen(vW,vec3(0,1,0)),lit=e.g/max(uFloorE0.g,1e-4);
#endif
#ifdef LAND
 // Round a building: grass, and what it stands on, at true size.
 vec2 p=vW.xz,dx=dFdx(p),dy=dFdy(p);float wide=length(dx)+length(dy),close=clamp(1.-wide*30.,0.,1.),pool=0.,damp=0.,out_=uYardK.x<.5?1.:yard(p);
 vec4 m=textureGrad(tMacro,p/26.,dx/26.,dy/26.),s=vec4(0,.5,.5,.5);float rough=.8,pits=1.,tar=0.,shift=textureGrad(tMacro,p/71.+vec2(.3,.1),dx/71.,dy/71.).b*7.;vec3 alb=vec3(0),n=vec3(0,1,0);
 // What brings its own ground lies in a gap of it.
 if(uYardK.x>3.5&&out_<0.)discard;
 out_+=.05*(vn(vec3(p*3.1,3.))-.5)*step(.5,uYardK.x)*step(uYardK.x,3.5);float edge=max(fwidth(out_),.004),side=smoothstep(-edge,edge,out_);
 float soaked=uWet;
#ifdef WET
 if(uRain.x>0.||uRain.w>0.)soaked=uRain.x*rained(vW,vec3(0,1,0));
#endif
 if(side<1.){
  if(uYardK.x<1.5){
   // Slabs in courses, each a little unlike the next.
   vec2 z=uYardK.zw,q=p/z;float r=floor(q.y);q.x+=.5*mod(r,2.);vec2 i=floor(q),e=(.5-abs(fract(q)-.5))*z,w=max(vec2(abs(dx.x)+abs(dy.x),abs(dx.y)+abs(dy.y)),1e-4),g=(1.-smoothstep(.0025-w*.6,.0025+w*.6,e))*min(vec2(1.),.0065/w);float joint=max(g.x,g.y),seen_=1.-smoothstep(.25,1.,max(w.x/z.x,w.y/z.y));vec3 h=rnd(ivec3(ivec2(i),41));
   s=many(tStones,p/.62,dx/.62,dy/.62,shift);float mean=textureLod(tStones,vec2(.5),12.).r;
   alb=vec3(.300,.290,.268)*(1.+seen_*(vec3(.30,.29,.27)*(h.x-.5)+vec3(.05,0.,-.05)*(h.y-.5)))*mix(1.,s.r/mean,.22)*mix(.74,1.22,m.r);
   alb=mix(alb,vec3(.050,.050,.038),joint*.80);alb*=1.-.22*smoothstep(.030,.0,min(e.x,e.y))*close;rough=mix(.74,.92,joint);pits=1.-.35*joint;
   vec2 tilt=(1.-s.ba*2.)*.25+(h.yz-.5)*.012*seen_;n=normalize(vec3(tilt.x,1.,tilt.y));
  }else{
   bool loose=uYardK.x>2.5;float T=loose?2.3:.9;s=many(tStones,p/T,dx/T,dy/T,shift);float mean=textureLod(tStones,vec2(.5),12.).r;
   if(loose){alb=vec3(.330,.300,.255)*mix(1.,s.r/mean,.8)*mix(.8,1.16,m.r);pits=mix(1.,.45+.75*s.g,close);rough=.9;vec2 tilt=(1.-s.ba*2.)*1.6;n=normalize(vec3(tilt.x,1.,tilt.y));}
   else{alb=vec3(.105,.104,.102)*(s.r/mean)*mix(.70,1.30,m.r)*mix(vec3(1.03,1.,.95),vec3(.97,1.,1.03),m.b);tar=m.a*(1.-.35*m.g);alb*=1.-.80*m.g;alb=mix(alb,vec3(.021,.021,.022),tar*.86);rough=mix(.68,.40,tar);vec2 tilt=(1.-s.ba*2.)*1.25*(1.-.7*tar);n=normalize(vec3(tilt.x,1.,tilt.y));pits=mix(1.,.50+.62*s.g,close)*(1.-.45*m.g);}
  }
  // A row of kerb stones keeps the grass out.
  if(uYardK.x<2.5){float k=smoothstep(-.125-edge,-.125+edge,out_);vec2 a=abs(p-uYard.xy)-uYard.zw;float along=a.x>a.y?p.y:p.x,gap=line(fract(along+.5)-.5,.004);alb=mix(alb,vec3(.37,.36,.335)*(.86+.2*m.r)*(1.-.7*gap)*(1.-.5*line(out_+.125,.004)),k);rough=mix(rough,.7,k);n=normalize(mix(n,vec3(0,1,0),k*.8));pits=mix(pits,1.,k);}
  if(soaked>0.){float low=m.b+(s.g-.35)*.05*close-.02*m.g;pool=smoothstep(.425+.03*soaked,.405+.03*soaked,low+.4*smoothstep(.55,.2,soaked))*step(.01,soaked)*step(uYardK.x,2.5);damp=max(pool,soaked*smoothstep(.78,.44,low));
   alb*=mix(1.,.44,damp);rough=mix(rough,.24,damp*.8);n=normalize(mix(n,vec3(0,1,0),max(pool,damp*.35)));pits=mix(pits,1.,pool);}
 }
 if(side>0.){
  // Grass: near by one looks down between the blades.
  const float T=1.5,H=.050;vec2 q=p/T,gx=dx/T,gy=dy/T;float near_=clamp(1.-wide*42.,0.,1.),down=0.;vec4 g;float o_=shift;
  if(near_>.01&&V.y>0.){vec2 go=-V.xz/max(V.y,.10)*H/T;float j=fract(ign(gl_FragCoord.xy)+uSeed*.61803399);
   for(int i=0;i<9;i++){down=(float(i)+j)/9.;g=many(tTurf,q+go*down*near_,gx,gy,o_);if(g.g>1.-down)break;}}
  else g=many(tTurf,q,gx,gy,o_);
  vec3 c=mix(lawn(p),lawn(p/(uBig*uShore)),smoothstep(30.,66.,far/uShore))*mix(1.,g.r*2.05,.35+.65*clamp(1.-wide*14.,0.,1.))*mix(vec3(1.),vec3(1.16,1.03,.86),clamp(g.r*1.6-.65,0.,1.))*(1.+.10*(m.r-.5));
  vec2 t=(1.-g.ba*2.)*.8*near_;c*=mix(vec3(1.),vec3(.66,.72,.62),soaked);
  s=mix(s,vec4(.5,1.,.5,.5),side);alb=mix(alb,c,side);rough=mix(rough,mix(.85,.55,soaked),side);pits=mix(pits,mix(.80,mix(.38,1.12,g.g),clamp(1.-wide*20.,0.,1.)),side);n=normalize(mix(n,normalize(vec3(t.x,1.,t.y)),side));pool*=1.-side;damp*=1.-side;tar*=1.-side;
  float r=length(p)/(uBig*uShore);pits*=mix(1.,.42,side*smoothstep(74.,92.,r+9.*(vn(vec3(p/(uBig*uShore)*.16,2.))-.5)));
 }
#else
 // An old runway: stones in tar, laid in strips, mended here and there.
 vec2 p=vW.xz;vec4 m=way(tMacro,p,grain/26.,vec2(0)),s;
 {float q=way(tMacro,p,grain/71.,vec2(.3,.1)).b*7.,i=floor(q),f=smoothstep(.3,.7,q-i);
  s=mix(way(tStones,p,grain/.9,.37*vec2(i*1.7,i*i*.61)),way(tStones,p,grain/.9,.37*vec2((i+1.)*1.7,(i+1.)*(i+1.)*.61)),f);}
 float mean=textureLod(tStones,vec2(.5),12.).r,close=clamp(1.-length(dFdx(p)+dFdy(p))*grain*90.,0.,1.);
 vec3 alb=uFloorA*(s.r/mean)*mix(.62,1.38,m.r)*mix(vec3(1.03,1.,.95),vec3(.97,1.,1.03),m.b);
 float rough=.66,tar=m.a*(1.-.35*m.g);
#if ENV<4
 // Lines of old paint: it is still there on top of the stones.
 {vec2 r=p/uBig;float w=max(line(r.x+7.4,.075),line(abs(r.x)-23.5,.15))*smoothstep(66.,64.,abs(r.y))*smoothstep(.20,.52,s.g*.75+m.r*.55+.12*(1.-close)-.10)*(1.-.8*m.g);
  alb=mix(alb,vec3(.52,.50,.45)*(.80+.3*m.r),w*.86);rough=mix(rough,.5,w);tar*=1.-w;}
#endif
 alb*=1.-.80*m.g;alb=mix(alb,vec3(.021,.021,.022),tar*.86);rough=mix(rough,.40,tar);
 vec2 tilt=(1.-s.ba*2.)*1.25*(1.-.7*tar)*HEAD;vec3 n=normalize(vec3(tilt.x,1.,tilt.y));
 float pits=mix(1.,.50+.62*s.g,close)*(1.-.45*m.g);
 // Water after the rain: damp everywhere, and standing where it is low.
 float pool=0.,damp=0.;
 if(uWet>0.){float low=m.b+(s.g-.35)*.05*close-.02*m.g;pool=smoothstep(.425+.03*uWet,.405+.03*uWet,low)*step(.01,uWet);damp=max(pool,uWet*smoothstep(.78,.44,low));
  alb*=mix(1.,.44,damp);rough=mix(rough,.24,damp*.8);n=normalize(mix(n,vec3(0,1,0),max(pool,damp*.35)));pits=mix(pits,1.,pool);}
#if ENV<4
 // Grass beside it.
 float side=beside(p/uBig);
 if(side>0.){vec3 g=turf(p/uBig);alb=mix(alb,g,side);rough=mix(rough,.9,side);pool*=1.-side;damp*=1.-side;pits=mix(pits,1.,side);n=normalize(mix(n,vec3(0,1,0),side));
  float r=length(p)/uBig;pits*=mix(1.,.42,side*smoothstep(74.,92.,r+9.*(vn(vec3(p/uBig*.16,2.))-.5)));}
#endif
#endif
#ifdef PHOTO
 vec3 c=alb/PI*e.rgb*pits,wd=alb*pits,sun=alb/PI*uSunC*max(dot(n,uSun),0.)*mix(1.,smoothstep(.08,.42,s.g+.5*uSun.y),.6*close);
#else
 vec3 c=alb/PI*(e.rgb*pits+uSunC*max(dot(n,uSun),0.)*seen*mix(1.,smoothstep(.08,.42,s.g+.5*uSun.y),.6*close));
#endif
 // Lamps of the car on the ground.
 {vec2 t=(vW.xz-uFloorR.xy)/uFloorR.zw*.5+.5,e=abs(t-.5)*2.;vec3 s=(textureLod(tShineF,t,0.).rgb*uAll.x+textureLod(tShineG,t,0.).rgb*uAll.y)*smoothstep(1.,.7,max(e.x,e.y));c+=alb/PI*s*uSpill*uPool;}
 for(int i=0;i<4;i++)if(uHead[i].w>0.){vec3 a=vW-uHead[i].xyz;float l=length(a);c+=alb/PI*vec3(1.,.985,.95)*uHead[i].w*thrown(a/l,uHeadD[i].xyz)*uHead[i].y/(l*l*l);}
 // What it mirrors: next to nothing when dry and seen from above.
 vec3 up=normalize(mix(n,vec3(0,1,0),.6)),still=vec3(0,1,0);
#ifdef WET
 if(pool>.01){vec2 r=ringed(vW.xz);still=normalize(vec3(-r.x,1.,-r.y));}
#endif
 float nv=max(dot(up,V),.02),F=(damp>.5?.021:.035)+.96*pow(1.-nv,5.),a=max(rough*rough,.02);
 if(seen>0.&&uSunS[0].w>0.){vec3 H=normalize(uSun+V);float nl=max(dot(n,uSun),0.),nh=max(dot(n,H),0.),w=mix(a,.004,pool);SUM+=min(uSunC*seen*nl*(.035+.96*pow(1.-max(dot(V,H),0.),5.))*ggx(nh,max(w*w,1e-5))*smith(max(dot(n,V),.03),max(nl,.03),w*w)*mix(.045+.12*s.g,1.,damp)*mix(1.,.25,SIDE),vec3(40.));}
 float dull=mix(rough,.03,pool);vec3 R=reflect(-V,normalize(mix(up,still,pool)));R.y=max(R.y,.012);
 vec3 sky=around(vW+vec3(0,.02*uBig,0),normalize(R),max(dull,.24));if(pool>.01)sky=mix(sky,behind(normalize(R),vec3(vW.x,uGround+.02*uBig,vW.z),uGround,uBig)*uAll.x,pool);
#if ENV<4
 float much=mix(.20,1.,max(pool,damp*.72))*mix(1.,.15,side);
#else
 float much=mix(.20,1.,max(pool,damp));
#endif
#ifdef PHOTO
 vec3 S=sky*F*much;c+=S;
#else
 if(uMirrorOn>.5){
  // The car upside down: sharp in a pool, smeared over damp stones, the more
  // the higher a place is.
  vec2 t=min(gl_FragCoord.xy*uView,uUvM);t+=n.xz*vec2(.010,.022)*(1.-pool)*close*damp+still.xz*vec2(.03,.05)*pool;float hi=textureLod(tMirror,t,4.).a;hi=max(hi-.25,0.)/.75;float lod=clamp(uGloss.x+mix(1.3+hi*4.,hi*.5,pool),0.,5.);vec4 r=vec4(0);float w=fract(ign(gl_FragCoord.xy)+uSeed*.61803399)*2.*PI;
  for(int i=0;i<8;i++)r+=textureLod(tMirror,clamp(t+vogel(i,8.,w)*uView*exp2(lod)*1.3,vec2(0),uUvM),lod);
  r/=8.;c+=(r.rgb+sky*mix(mix(.35,1.,lit),1.-clamp(r.a*4.,0.,1.),pool))*F*much*uGloss.y;
 }else c+=sky*F*much*mix(.3,1.,lit);
#endif
#if ENV<4
 // Where the trees begin the ground ends.
 float k=smoothstep(72.,100.,far/uShore);c=mix(c,behind(-V,uEye,uGround,uBig)*uAll.x,k);
#else
 float k=1.-exp(-pow(far/uFlat,1.6));c=mix(c,behind(normalize(vec3(-V.x,.002,-V.z)),uEye,uGround,uBig)*uAll.x,k);
#endif
#ifdef PHOTO
 {vec3 w=uOutW*(1.-k);g0=vec4(vW,3.);g1=vec4(normalize(mix(up,vec3(0,1,0),pool)),dull);g2=vec4(S*w,0.);g3=vec4(wd*w,0.);g4=vec4(F*much*w,0.);g5=vec4(max(c,0.)*uOutW,0.);g6=vec4(max(sun,0.)*w,0.);}
#endif
 o=vec4(max(c,0.)*uOutW,0.);}
#else
void main(){
 vec3 V=normalize(uEye-vW);float far=length(vW.xz)/uBig;vec4 e=floorAt(vW.xz,0.);e.rgb*=stands(vW.xz);
#ifdef PHOTO
 float seen=1.;e=vec4(uFloorE0,1.);
#else
 float seen=sunSeen(vW,vec3(0,1,0));
#endif
 vec3 alb=uFloorA;
 float fine=texture(tDetail,vW.xz/uBig*.9).g,wide=texture(tDetail,vW.xz/uBig*.11).r;alb*=.96+.05*wide+.03*(fine-.5);
 vec3 c=alb/PI*(e.rgb+uSunC*max(uSun.y,0.)*seen);
 // Lamps of the car on the ground.
 {vec2 t=(vW.xz-uFloorR.xy)/uFloorR.zw*.5+.5,e=abs(t-.5)*2.;vec3 s=(textureLod(tShineF,t,0.).rgb*uAll.x+textureLod(tShineG,t,0.).rgb*uAll.y)*smoothstep(1.,.7,max(e.x,e.y));c+=alb/PI*s*uSpill*uPool;}
 for(int i=0;i<4;i++)if(uHead[i].w>0.){vec3 a=vW-uHead[i].xyz;float l=length(a);c+=alb/PI*vec3(1.,.985,.95)*uHead[i].w*thrown(a/l,uHeadD[i].xyz)*uHead[i].y/(l*l*l);}
 // Near lamps: the light fades to the sides of the room.
 float falls=mix(uGloss.w,1.,exp(-far*far*uGloss.z));c*=falls;
 float nv=max(V.y,1e-3),F=.04+.96*pow(1.-nv,5.);
 vec2 t=gl_FragCoord.xy*uView;
#ifndef PHOTO
 if(uMirrorOn>.5){
  // Sharp where things touch the floor, softer the higher they are.
  float up=max(textureLod(tMirror,min(t,uUvM),4.).a-.25,0.)/.75;float lod=clamp(uGloss.x+up*3.2,0.,5.);vec4 m=vec4(0);float a=fract(ign(gl_FragCoord.xy)+uSeed*.61803399)*2.*PI;
  for(int i=0;i<8;i++)m+=textureLod(tMirror,min(t+vogel(i,8.,a)*uView*exp2(lod)*1.3,uUvM),lod);
  m/=8.;c+=m.rgb*F*uGloss.y;}
#endif
 vec3 S;{vec3 R=reflect(-V,vec3(0,1,0));S=behind(vec3(R.x,abs(R.y),R.z),uEye,uGround,uBig)*F*.35*uAll.x;c+=S;}
 float k=smoothstep(uFlat*.45,uFlat,far);c=mix(c,behind(-V,uEye,uGround,uBig)*uAll.x,k);
#ifdef PHOTO
 {vec3 w=uOutW*(1.-k);g0=vec4(vW,3.);g1=vec4(0,1,0,mix(.15,.30,clamp(uGloss.x*.5,0.,1.)));g2=vec4(S*w,0.);g3=vec4(alb*falls*w,0.);g4=vec4(F*uGloss.y*w,0.);g5=vec4(max(c,0.)*uOutW,0.);g6=vec4(alb/PI*uSunC*max(uSun.y,0.)*falls*w,0.);}
#endif
 o=vec4(max(c,0.)*uOutW,0.);}
#endif`;
  // Deep water under its surface, before anything stands in it.
  S.deepF = NOISE + LIGHT + `in vec3 vW;out vec4 o;uniform vec3 uOutW;void main(){o=vec4(deep(vW.xz)*uOutW,0.);}`;
  // Which places on the water line lie inside the hull: rays go out level to
  // all sides, and from inside next to none gets away.
  S.hullF = BV.TREE + `in vec2 vT;out vec4 o;uniform vec4 uHullR;uniform vec3 uD;uniform float uGround;
void main(){vec2 p=(vT*2.-1.)*uHullR.zw+uHullR.xy;Hit h;vec3 t;o=vec4(meet(vec3(p.x,uGround+.0007,p.y),uD,1e9,true,h,t)?0.:.0628);}`;
  // Small waves in one picture that repeats: slope, its square, and where wind
  // touches the water.
  S.waves = NOISE + `in vec2 vT;out vec4 o;
void main(){vec2 s=vec2(0);float w=0.,all=0.;
 for(int i=0;i<44;i++){vec3 r=rnd(ivec3(i,3,5)),q=rnd(ivec3(i,8,2));float m=2.*pow(15.,(float(i)+r.x)/44.),t=(r.y+r.z+q.x-1.5)*1.5+.6;vec2 k=round(m*vec2(cos(t),sin(t)));float n=length(k);if(n<.5)continue;float a=pow(n,-.22);
  s+=k/n*a*cos(2.*PI*(dot(k,vT)+q.y));all+=a*a*.5;}
 for(int i=0;i<14;i++){vec3 r=rnd(ivec3(i,31,7));vec2 k=round((1.+3.6*r.x)*vec2(cos(r.y*6.3),sin(r.y*6.3)));w+=cos(2.*PI*(dot(k,vT)+r.z))/length(max(abs(k),vec2(.7)));}
 s/=sqrt(all);o=vec4(s,dot(s,s),clamp(.5+w*.17,0.,1.));}`;

  // The car upside down, for the floor to show. Alpha keeps how high it is.
  // For water it keeps where there is something at all. What is under water
  // stays out, but closes the hole that the hull has at the water line.
  S.mirrorF = S.carF.replace('o=vec4(max(col,0.),max(emit.r,max(emit.g,emit.b)));}', 'o=vec4(max(col,0.),uWater>.5?1.:.25+.75*clamp((vW.y-uGround)/uBig,0.,1.));}').replace(' float sunk=-1.;\n#ifdef WATER', ' float sunk=-1.;\n#ifdef WATER\n if(vW.y<uGround){float y=2.*uGround-vW.y;vec3 s=mix(uEye,vec3(vW.x,y,vW.z),(uEye.y-uGround)/max(uEye.y-y,1e-4));if(uEye.y<=y||outside(s.xz))discard;}');

  // ---- light worked out once for each vehicle, by rays (tree.js). Every
  // pixel of these pictures is one point of the vehicle.
  const POINT = `
uniform sampler2D tPos,tDir;uniform vec3 uD,uC;uniform float uW,uGround,uBig;
// How far off its place a ray starts: small things have small gaps.
#define OFF min(uBig,1.)
const float PI=3.14159265;
float lum(vec3 c){return dot(c,vec3(.2126,.7152,.0722));}
// Points of large plates have eight places to start from, spread over what they stand for.
uniform sampler2D tStart;uniform int uTurn;
vec3 from(vec4 p){if(p.w>-.5)return p.xyz;int j=(int(.5-p.w)-1)*8+uTurn;return texelFetch(tStart,ivec2(j&1023,j>>10),0).xyz;}
`;
  // Which of those places are free: not under something that stands there, nor inside it.
  S.startA = BV.TREE + `uniform sampler2D tA,tDir;out vec4 o;
void main(){vec4 p=texelFetch(tA,ivec2(gl_FragCoord.xy),0);int v=int(p.w+.5);vec3 n=texelFetch(tDir,ivec2(v&1023,v>>10),0).xyz;Hit h;vec3 tint;
 o=vec4(p.xyz,meet(p.xyz+n*.004,n,6.,false,h,tint)&&(h.back||h.t<.3)?0.:1.);}`;
  // Another one in the place of each that is not.
  S.startB = `uniform sampler2D tA,tB,tPos;out vec4 o;
void main(){ivec2 i=ivec2(gl_FragCoord.xy);int j=i.y*1024+i.x,b=j&~7;for(int k=0;k<8;k++){int q=b+((j+k)&7);o=texelFetch(tA,ivec2(q&1023,q>>10),0);if(o.w>.5)return;}
 int v=int(texelFetch(tB,i,0).w+.5);o=vec4(texelFetch(tPos,ivec2(v&1023,v>>10),0).xyz,0.);}`;
  // Straight from the sky (0), from the sun (1), from the lit floor (2): how
  // much, from which side, and what the sun alone gives.
  S.bakeF = BV.TREE + POINT + `
layout(location=0)out vec4 o0;layout(location=1)out vec4 o1;layout(location=2)out vec4 o2;
uniform sampler2D tFloorE;uniform vec4 uFloorR,uFloorA2;uniform vec3 uFloorE0,uSunC,uRim;uniform float uSunY,uShut;uniform int uKind;
void main(){ivec2 i=ivec2(gl_FragCoord.xy);vec3 n=texelFetch(tDir,i,0).xyz;float c=dot(n,uD);if(c<=.001)discard;vec4 p4=texelFetch(tPos,i,0);bool open_=uKind!=1&&uShut>.5&&p4.w>.5;if(open_&&uShut>1.5)discard;vec3 p=from(p4);
 if(uKind==2&&p.y<uGround-.02*uBig)discard;
 float t=max(p.y-uGround,0.)/max(-uD.y,.02);Hit h;vec3 tint;if(meet(p+(n*.0065+uD*.005)*OFF,uD,uKind==2?t:1e9,true,h,tint))discard;
 // What comes through glass is worked out by itself: here only an open door counts.
 if(open_&&min(tint.r,min(tint.g,tint.b))<.999)discard;
 o0=o1=o2=vec4(0);if(uKind==1){o2=vec4(tint*c*uC.x,0.);return;}
 vec3 l=uC;
 if(uKind==2){vec2 g=p.xz+uD.xz*t,f=(g-uFloorR.xy)/uFloorR.zw*.5+.5;vec2 e=abs(f-.5)*2.;float k=smoothstep(1.,.86,max(e.x,e.y));
  vec4 s=mix(vec4(uFloorE0,1.),textureLod(tFloorE,clamp(f,0.,1.),2.),k);l=uFloorA2.rgb/PI*(s.rgb+uSunC*uSunY*s.a)*uW*mix(1.,uFloorA2.w,smoothstep(3.,14.,length(g)/uBig));
  // Water also mirrors the low sky, the flatter the more, and scatters light in it.
  if(uRim.g>0.){float m=1.+uD.y;l+=uRim*uW*(.02+.60*m*m*m*m);l+=vec3(.040,.040,.038)/PI*(uFloorE0+uSunC*uSunY)*uW;}}
 l*=tint;o0=vec4(l*c,c*uW/PI);o1=vec4(uD*lum(l),0.);}`;
  // Through a place on a window: what is outside in that direction.
  S.bakePaneF = BV.TREE + POINT + `
layout(location=0)out vec4 o0;layout(location=1)out vec4 o1;layout(location=2)out vec4 o2;uniform samplerCube tEnv;uniform vec3 uN,uFloorL;
void main(){ivec2 i=ivec2(gl_FragCoord.xy);vec4 p=texelFetch(tPos,i,0);if(p.w<.5)discard;vec3 n=texelFetch(tDir,i,0).xyz,q=uD-p.xyz;float l2=dot(q,q),t=sqrt(l2);q/=t;float c=dot(n,q),s=-dot(uN,q);if(c<=.001||s<=.02)discard;
 Hit h;vec3 tint;if(meet(p.xyz+(n*.010+q*.004)*OFF,q,t-.03*OFF,true,h,tint))discard;float w=c*s*uW/(l2+max(.006,.5*uW));
 vec3 l=mix(textureLod(tEnv,q,3.5).rgb,uFloorL,smoothstep(.02,-.10,q.y))*uC;o0=vec4(l*w,w/PI);o1=vec4(q*lum(l)*w/max(c,.05),0.);o2=vec4(0);}`;
  // From the lamp in the roof: `uD` is a place on it.
  S.bakeRoomF = BV.TREE + POINT + `out vec4 o;uniform float uNear;
void main(){ivec2 i=ivec2(gl_FragCoord.xy);vec3 n=texelFetch(tDir,i,0).xyz,p=texelFetch(tPos,i,0).xyz,q=uD-p;float t=length(q);q/=t;float c=dot(n,q);if(c<=.001||q.y<=0.||t>4.)discard;
 Hit h;vec3 tint;if(meet(p+n*.010+q*.004,q,t-.003,true,h,tint))discard;o=vec4(uC*tint*c*(q.y*.7+.3)/max(t*t,uNear),0.);}`;
  // From everything the vehicle itself shows in one direction.
  S.bounceF = BV.TREE + POINT + `
layout(location=0)out vec4 o0;layout(location=1)out vec4 o1;layout(location=2)out vec4 o2;uniform sampler2D tSkinA,tSkinB;uniform vec3 uMost;uniform float uOnly;
void main(){ivec2 i=ivec2(gl_FragCoord.xy);vec3 n=texelFetch(tDir,i,0).xyz;float c=dot(n,uD);if(c<=.001)discard;vec4 p4=texelFetch(tPos,i,0);vec3 p=from(p4);float w=uW;if(uOnly>.5){if(p4.w<.5)discard;}else if(p4.w>.5)w*=.54;
 Hit h;vec3 tint;if(!meet(p+(n*.0065+uD*.005)*OFF,uD,1e9,false,h,tint))discard;
 // How much of what it sees is the back of a skin: then it lies inside of another part.
 if(h.back){o0=vec4(0,0,0,c*uW/PI);o1=o2=vec4(0);return;}
 vec3 k=vec3(1.-h.b.x-h.b.y,h.b),a=vec3(0),b=vec3(0);for(int j=0;j<3;j++){ivec2 q=ivec2(h.v[j]&1023,h.v[j]>>10);a+=texelFetch(tSkinA,q,0).rgb*k[j];b+=texelFetch(tSkinB,q,0).rgb*k[j];}
 a*=tint;b*=tint;if(p4.w>.5)a=min(a,uMost);o0=vec4(a*c*w,0.);o1=vec4(uD*lum(a)*w,0.);o2=vec4(b*c*w,0.);}`;
  // What each point gives back of all the light it has so far.
  S.skinF = `layout(location=0)out vec4 o0;layout(location=1)out vec4 o1;uniform sampler2D tAlb,tE0,tE1,tX0,tR0,tR1,tTree;uniform ivec2 uTree;uniform vec3 uSunC;
void main(){ivec2 i=ivec2(gl_FragCoord.xy);vec4 a=texelFetch(tAlb,i,0);int m=uTree.y+int(a.a*255.+.5)*4;a.rgb*=texelFetch(tTree,ivec2(m&2047,m>>11),0).rgb/3.14159265;
 o0=vec4(a.rgb*(texelFetch(tE0,i,0).rgb+texelFetch(tE1,i,0).rgb+uSunC*texelFetch(tX0,i,0).rgb),0.);o1=vec4(a.rgb*(texelFetch(tR0,i,0).rgb+texelFetch(tR1,i,0).rgb),0.);}`;
  S.sumF = `layout(location=0)out vec4 o0;layout(location=1)out vec4 o1;layout(location=2)out vec4 o2;uniform sampler2D tE0,tE1,tM0,tM1,tR0,tR1,tX0;
void main(){ivec2 i=ivec2(gl_FragCoord.xy);vec4 a=texelFetch(tE0,i,0);o0=vec4(a.rgb+texelFetch(tE1,i,0).rgb,a.a);o1=vec4(texelFetch(tM0,i,0).rgb+texelFetch(tM1,i,0).rgb,texelFetch(tE1,i,0).a);o2=vec4(texelFetch(tR0,i,0).rgb+texelFetch(tR1,i,0).rgb,texelFetch(tX0,i,0).r);}`;
  S.softF = `out vec4 o;uniform sampler2D tA;void main(){ivec2 q=ivec2(gl_FragCoord.xy),m=textureSize(tA,0)-1;vec4 s=vec4(0);for(int y=-2;y<3;y++)for(int x=-2;x<3;x++)s+=texelFetch(tA,clamp(q+ivec2(x,y),ivec2(0),m),0)*exp(-.42*float(x*x+y*y));o=s/7.3365;}`;
  S.bakeFloorF = NOISE + BV.TREE + `in vec2 vT;out vec4 o;uniform vec4 uFloorR;uniform vec3 uC,uD;uniform float uOnlySun,uGround,uBig,uLoose;uniform int uNth;
void main(){vec2 p=(vT*2.-1.)*uFloorR.zw+uFloorR.xy;Hit h;vec3 tint,d=uD;
 if(uLoose>0.){vec2 u=rnd(ivec3(ivec2(gl_FragCoord.xy),uNth)).xy;float r=sqrt(u.x)*uLoose,t=2.*PI*u.y;vec3 T=normalize(cross(uD,vec3(.31,.2,.93))),B=cross(uD,T);d=normalize(uD+T*(r*cos(t))+B*(r*sin(t)));d.y=max(d.y,.008);}
 if(meet(vec3(p.x,uGround+.0015*uBig,p.y),d,1e9,true,h,tint))discard;
 o=uOnlySun>.5?vec4(0,0,0,uC.x*dot(tint,vec3(.3333))):vec4(uC*uD.y*tint,0.);}`;

  // ---- marks painted into the wear map (SHADING.md, "Marks")
  S.markV = BELT + `layout(location=0)in vec3 aP;layout(location=1)in vec4 aN;layout(location=2)in vec4 aU;
uniform float uWear,uCount;uniform vec4 uA[16],uB[16];uniform mat4 uBack;out vec3 vP,vN;
void main(){vec3 t;vec4 q=carry(linkOf(aN.w),t);vP=(uBack*vec4(turned(q,aP)+t,1.)).xyz;vN=mat3(uBack)*turned(q,aN.xyz);float near=1e9;
 for(int i=0;i<int(uCount);i++){vec3 a=uA[i].xyz,b=uB[i].xyz;vec3 ab=b-a;float t=clamp(dot(vP-a,ab)/max(dot(ab,ab),1e-9),0.,1.);near=min(near,distance(vP,a+ab*t)-uA[i].w*2.4);}
 gl_Position=near>.28?vec4(2.,2.,2.,1.):vec4(aU.xy*uWear*2.-1.,0.,1.);}`;
  S.markF = NOISE + `in vec3 vP,vN;out vec4 o;uniform float uCount,uKind;uniform vec4 uA[16],uB[16],uN[16];
float n2(vec2 p,float s){return vn(vec3(p,s));}
void main(){
 float best=0.,sum=0.;vec3 n=normalize(vN);
 for(int i=0;i<int(uCount);i++){
  vec3 a=uA[i].xyz,b=uB[i].xyz,m=uN[i].xyz;float r=uA[i].w,k=uB[i].w,seed=uN[i].w;
  vec3 ab=b-a;float l2=dot(ab,ab),t=l2>1e-9?clamp(dot(vP-a,ab)/l2,0.,1.):0.;vec3 d=vP-a-ab*t;
  float h=dot(d,m);if(abs(h)>r*2.+.05||dot(n,m)<-.25)continue;
  vec3 f=d-m*h;float x=length(f)/r;
  if(uKind<.5){ // a splash of mud: ragged, with drops thrown round it
   if(x>2.3)continue;
   vec3 u=normalize(abs(m.y)<.9?cross(m,vec3(0,1,0)):cross(m,vec3(1,0,0))),w=cross(m,u);vec2 q=vec2(dot(f,u),dot(f,w))/r;float an=atan(q.y,q.x);
   vec2 e=vec2(cos(an),sin(an));float edge=.42+.34*n2(e*1.9,seed)+.30*pow(n2(e*7.,seed+3.),3.)*1.6;
   float v=smoothstep(edge*1.10,edge*.45,x)*(.75+.5*n2(q*7.,seed));
   for(int s=0;s<2;s++){float g=s==0?3.2:6.5;vec2 p=q*g,c=floor(p);for(int y=-1;y<=1;y++)for(int z=-1;z<=1;z++){vec2 j=c+vec2(y,z);vec3 z3=rnd(ivec3(ivec2(j),int(seed)+s*31));
     float away=length((j+.5)/g);float big=(.12+.36*z3.z*z3.z)*smoothstep(2.1,.5,away);if(z3.x*1.3>away*.62)v=max(v,smoothstep(big,big*.35,length(p-j-.2-z3.xy*.6))*.85);}}
   sum+=v*k;
  }else if(uKind<1.5){float v=exp(-x*x*2.2)*(.55+.9*fbm(vP*14.+seed,3));sum+=v*k;}
  else if(uKind<2.5){ // scratch: fine lines side by side
   if(x>1.)continue;vec3 way=l2>1e-9?normalize(ab):vec3(0,1,0),side=normalize(cross(way,m)+1e-6);float c=dot(f,side)/r,s=dot(vP,way);
   float li=pow(vn(vec3(c*5.5+seed,s*3.,seed)),1.2)*.55+.45*(1.-smoothstep(.0,.42,abs(c+.14*sin(s*9.+seed))));
   best=max(best,li*(1.-x*x*.75)*k*(.72+.5*vn(vec3(s*26.,seed,c))));}
  else if(uKind<3.5){float q=max(0.,1.-x*x);best=max(best,q*q*k);}
  else{float v=smoothstep(1.,.25,x+.35*(vn(vP*34.+seed)-.5));sum+=v*k;}
 }
 float v=max(best,sum);if(v<=.002)discard;
 o=vec4(v);}`;
  S.settleV = `layout(location=0)in vec3 aP;layout(location=1)in vec4 aN;layout(location=2)in vec4 aU;uniform float uWear;out vec4 vU;out float vUp;void main(){vU=aU;vUp=max(normalize(aN.xyz).y,0.);gl_Position=vec4(aU.xy*uWear*2.-1.,0.,1.);}`;
  S.settleF = `in vec4 vU;in float vUp;out vec4 o;uniform sampler2D tGuide;uniform vec4 uM[13];uniform vec2 uLv;
void main(){float b=uM[5].w>.5?texture(tGuide,uM[5].w>1.5?vU.zw:vU.xy*uM[3].w).b:.35;o=vec4(uLv.x*(.2+1.5*b),uLv.y*(.35+.65*vUp),0.,0.);}`;
  S.coverV = `layout(location=0)in vec3 aP;layout(location=2)in vec4 aU;uniform float uWear;void main(){gl_Position=vec4(aU.xy*uWear*2.-1.,0.,1.);}`;
  S.coverF = `out vec4 o;void main(){o=vec4(1);}`;
  // Over the borders of the islands, so that nothing thin shows at seams.
  S.spreadF = `in vec2 vT;out vec4 o;uniform sampler2D tA,tB;
void main(){ivec2 p=ivec2(gl_FragCoord.xy),s=textureSize(tA,0);if(texelFetch(tB,p,0).r>.5){o=texelFetch(tA,p,0);return;}
 vec4 c=vec4(0);float k=0.;for(int r=1;r<=3&&k<.5;r++)for(int i=0;i<8;i++){float a=float(i)*.7853982;ivec2 q=p+ivec2(round(vec2(cos(a),sin(a))*float(r)));if(any(lessThan(q,ivec2(0)))||any(greaterThanEqual(q,s)))continue;if(texelFetch(tB,q,0).r>.5){c+=texelFetch(tA,q,0);k+=1.;}}
 o=k>.5?c/k:vec4(0);}`;

  // ---- what lies under the pointer
  S.pickV = S.carV;
  S.pickF = `in vec3 vP,vNo,vW;in vec4 vU;in vec4 vE;flat in int vK;layout(location=0)out vec4 a;layout(location=1)out vec4 b;uniform float uId;void main(){a=vec4(vP,uId+1.);b=vec4(normalize(vNo)*(gl_FrontFacing?1.:-1.),vK);}`;

  // ---- wireframe: real edges only, always as thin on the screen
  S.wireV = NOISE + DENT + BELT + `uniform usampler2D tIdx;uniform sampler2D tPos;uniform mat4 uVP,uAnim;uniform float uSoft;out vec3 vB;flat out uint vF;out float vZ;
void main(){int t=gl_VertexID/3;uint k=texelFetch(tIdx,ivec2(gl_VertexID&2047,gl_VertexID>>11),0).r;bool on=uBelt.x>.5;int i=int(k&(on?0x1fffffu:0x1fffffffu));
 vF=k>>29;vB=vec3(gl_VertexID%3==0,gl_VertexID%3==1,gl_VertexID%3==2);vec3 p=texelFetch(tPos,ivec2(i&1023,i>>10),0).xyz;vec3 q=p;
 if(uSoft>.5)for(int j=0;j<int(uDentN);j++){vec3 g,w;float h=dent(p,j,g,w);q+=w*h;}
 if(on){vec3 t;vec4 r=carry(int(k>>21&255u),t);q=turned(r,q)+t;}
 gl_Position=uVP*(uAnim*vec4(q,1.));vZ=gl_Position.w;}`;
  S.wireF = `in vec3 vB;flat in uint vF;in float vZ;out vec4 o;uniform vec4 uLine;uniform float uWide;
void main(){vec3 d=vB/max(fwidth(vB),vec3(1e-6));float e=1e9;if((vF&1u)!=0u)e=min(e,d.z);if((vF&2u)!=0u)e=min(e,d.x);if((vF&4u)!=0u)e=min(e,d.y);
 // Where quads get smaller than a few pixels the lines fade.
 vec3 g=fwidth(vB);float small=max(max(g.x,g.y),g.z);float k=1.-smoothstep(uWide-.5,uWide+.6,e);k*=mix(1.,.30,smoothstep(.09,.50,small));
 if(k<.01)discard;o=vec4(uLine.rgb,uLine.a*k);}`;

  // ---- the finished picture
  S.accF = `in vec2 vT;out vec4 o;uniform sampler2D tA;uniform vec2 uUv;void main(){vec4 t=texture(tA,vT*uUv);vec3 c=min(t.rgb,vec3(4000.));float m=max(c.r,max(c.g,c.b));o=vec4(c/(1.+m),clamp(t.a/max(m,1e-4),0.,1.));}`;
  // Several pictures of lamps in one.
  S.mergeF = `in vec2 vT;out vec4 o;uniform sampler2D tA,tB,tC,tE0,tE1;uniform vec2 uUv;uniform float uK[5];
vec3 all=vec3(0),own=vec3(0);
void add(sampler2D s,float k){if(k<=0.)return;vec4 t=texture(s,vT*uUv);vec3 c=t.rgb/max(1.-max(t.r,max(t.g,t.b)),.0025)*k;all+=c;own+=c*t.a;}
void main(){add(tA,uK[0]);add(tB,uK[1]);add(tC,uK[2]);add(tE0,uK[3]);add(tE1,uK[4]);float m=max(all.r,max(all.g,all.b));o=vec4(all/(1.+m),clamp(max(own.r,max(own.g,own.b))/max(m,1e-4),0.,1.));}`;
  S.downF = `in vec2 vT;out vec4 o;uniform sampler2D tA,tC;uniform vec2 uPx,uUv;uniform float uFirst,uAlso;
// The first step takes only what places shine by themselves.
vec3 own(vec4 t){vec3 c=t.rgb;float m=max(c.r,max(c.g,c.b));c/=max(1.-m,.0025);return c*(t.a*min(1.,24./max(max(c.r,max(c.g,c.b)),1e-3)));}
vec3 g(vec2 d){vec2 q=min(vT*uUv+d*uPx,uUv-uPx*.5);vec4 t=texture(tA,q);return uFirst>.5?own(t)+own(texture(tC,q))*uAlso:t.rgb;}
void main(){vec3 a=g(vec2(-1,-1))+g(vec2(1,-1))+g(vec2(-1,1))+g(vec2(1,1)),b=g(vec2(-2,-2))+g(vec2(2,-2))+g(vec2(-2,2))+g(vec2(2,2)),c=g(vec2(0,-2))+g(vec2(-2,0))+g(vec2(2,0))+g(vec2(0,2));
 o=vec4(a*.125+b*.03125+c*.0625+g(vec2(0))*.125,1.);}`;
  S.upF = `in vec2 vT;out vec4 o;uniform sampler2D tA;uniform vec2 uPx,uUv;uniform float uK;
vec3 g(vec2 d){return texture(tA,min(vT*uUv+d*uPx,uUv-uPx*.5)).rgb;}
void main(){vec3 c=g(vec2(0))*4.+(g(vec2(-1,0))+g(vec2(1,0))+g(vec2(0,-1))+g(vec2(0,1)))*2.+g(vec2(-1,-1))+g(vec2(1,-1))+g(vec2(-1,1))+g(vec2(1,1));o=vec4(c/16.,uK);}`;
  S.postF = NOISE + `in vec2 vT;out vec4 o;uniform sampler2D tA,tB,tC;uniform vec2 uUv,uUvB,uPx,uLamp;uniform float uExp,uFlat,uSharp,uSat,uTone,uAlso;uniform vec2 uAspect;
vec3 lin(vec3 c){return c/max(1.-max(c.r,max(c.g,c.b)),.0025);}
vec3 agx(vec3 c){
 c=mat3(.842479062253094,.0423282422610123,.0423756549057051,.0784335999999992,.878468636469772,.0784336,.0792237451477643,.0791661274605434,.879142973793104)*c;
 c=clamp((log2(max(c,1e-10))+12.47393)/(4.026069+12.47393),0.,1.);vec3 a=c*c,b=a*a;
 c=15.5*b*a-40.14*b*c+31.96*b-6.868*a*c+.4298*a+.1191*c-.00232;
 c=pow(max(c,0.),vec3(uTone<-.5?-uTone:1.32));float m=dot(c,vec3(.2126,.7152,.0722));c=m+(c-m)*uSat;
 c=mat3(1.19687900512017,-.0528968517574562,-.0529716355144438,-.0980208811401368,1.15190312990417,-.0980434501171241,-.0990297440797205,-.0989611768448433,1.15107367264116)*c;
 return pow(max(c,0.),vec3(2.2));}
// Keeps colours as they are and only bends the brightest.
vec3 plain(vec3 c){float x=min(c.r,min(c.g,c.b)),o=x<.08?x-6.25*x*x:.04;c-=o;float p=max(c.r,max(c.g,c.b));if(p<.76)return c;
 float d=.24,q=1.-d*d/(p+d-.76);c*=q/p;return mix(c,vec3(q),1.-1./(.15*(p-q)+1.));}
vec3 shown(vec3 c){c=clamp(c,0.,1.);return mix(c*12.92,1.055*pow(c,vec3(1./2.4))-.055,step(.0031308,c));}
void main(){vec2 t=vT*uUv;vec4 t0=texture(tA,t);vec3 m=t0.rgb;
 // A little of what small lenses lose is put back.
 if(uSharp>0.){vec3 a=texture(tA,t+vec2(uPx.x,0)).rgb,b=texture(tA,t-vec2(uPx.x,0)).rgb,c=texture(tA,t+vec2(0,uPx.y)).rgb,d=texture(tA,t-vec2(0,uPx.y)).rgb;
  vec3 lo=min(m,min(min(a,b),min(c,d))),hi=max(m,max(max(a,b),max(c,d)));m=clamp(m+(m*4.-a-b-c-d)*uSharp,lo,hi);}
 vec3 c=lin(m);
 if(uFlat<.5){vec4 t1=texture(tC,t);vec3 sig=lin(t1.rgb)*uAlso;vec2 q=(vT-.5)*uAspect;float dim=1.-.34*smoothstep(.25,1.1,length(q));c*=dim*uExp;sig*=dim*uExp;
  // Lamps go their own way: a deep edge, a hot core, a halo, and red stays red.
  vec3 e=c*t0.a+sig*t1.a,b=texture(tB,vT*uUvB).rgb*uExp*dim;c=max(c+sig-e,0.);c=uTone>.5?plain(c):agx(c);
  float hi=max(e.r,max(e.g,e.b)),core=hi>1e-3?clamp(max(b.r,max(b.g,b.b))/hi,0.,1.):0.;
  vec3 x=e*uLamp.x*mix(.55,1.6,core*core)+b*uLamp.y;x+=max(x.r,max(x.g,x.b))*vec3(.010,.013,.007);
  c=1.-(1.-clamp(c,0.,1.))*exp(-x);}
 c=shown(c);
 vec3 r=rnd(ivec3(ivec2(gl_FragCoord.xy),1))+rnd(ivec3(ivec2(gl_FragCoord.xy),2))-1.;
 // A little grain, as film and sensors have: least where it is bright or black.
 if(uFlat<.5){float l=dot(c,vec3(.3,.6,.1)),g=rnd(ivec3(ivec2(gl_FragCoord.xy),5)).x+rnd(ivec3(ivec2(gl_FragCoord.xy),6)).y-1.;c+=g*.0115*sqrt(max(l,0.))*(1.05-l);}
 o=vec4(c+r/255.,1.);}`;
  S.copyF = `in vec2 vT;out vec4 o;uniform sampler2D tA;uniform vec2 uUv;void main(){o=texture(tA,vT*uUv);}`;
})();
