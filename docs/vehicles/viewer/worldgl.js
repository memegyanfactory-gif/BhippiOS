// The shaders of the world: many pieces at once, the land under them, water,
// rain. The sky and what lies far off come from the place (scene.js).
'use strict';
(() => {
  const BV = window.BV, S = BV.S, { NOISE } = S.BITS;

  // What a point of the world gets: sun with its shadow, the light of the sky,
  // the pools of light under the lamps at night, haze with the distance.
  const AIR = `
precision highp sampler2DArray;
uniform samplerCube tEnv;uniform sampler2DShadow tShade;uniform sampler2D tPool,tNearPool;
uniform vec3 uEye,uSun,uSunC;uniform vec3 uSH[9];uniform float uLods,uSeed,uWet,uTime,uLamp;
uniform mat4 uCasc[4];uniform vec4 uCascK[4];uniform vec4 uPoolR,uNearR,uHaze;
vec3 shE(vec3 n){return max(vec3(0),uSH[0]+uSH[1]*n.y+uSH[2]*n.z+uSH[3]*n.x+uSH[4]*(n.x*n.y)+uSH[5]*(n.y*n.z)+uSH[6]*(3.*n.z*n.z-1.)+uSH[7]*(n.x*n.z)+uSH[8]*(n.x*n.x-n.y*n.y));}
float sunSeen(vec3 P,vec3 N){
 if(uSunC.r+uSunC.b<=1e-5)return 0.;float j=ign(gl_FragCoord.xy+vec2(uSeed*17.,uSeed*31.));
 for(int i=0;i<4;i++){
  vec3 q=(uCasc[i]*vec4(P+N*uCascK[i].x*1.6,1.)).xyz;float e=uCascK[i].z+.03*j;if(any(lessThan(q.xy,vec2(e)))||any(greaterThan(q.xy,vec2(1.-e)))||q.z>.999)continue;
  float a=j*2.*PI,s=0.;vec2 c=vec2(i&1,i>>1);for(int k=0;k<8;k++)s+=texture(tShade,vec3((q.xy+vogel(k,8.,a)*uCascK[i].y+c)*.5,q.z-uCascK[i].w));return s*.125;}
 return 1.;}
// The light of the lamps on the ground, and what of it reaches a place higher up.
vec3 pool(vec3 P,vec3 N,float ground){
 if(uLamp<=0.)return vec3(0);vec2 t=(P.xz-uPoolR.xy)/uPoolR.zw+.5,u=(P.xz-uNearR.xy)/uNearR.zw+.5;vec3 c=vec3(0);
 if(all(greaterThan(t,vec2(0)))&&all(lessThan(t,vec2(1))))c+=texture(tPool,t).rgb;if(all(greaterThan(u,vec2(0)))&&all(lessThan(u,vec2(1))))c+=texture(tNearPool,u).rgb*(ground>.5?1.:.75);
 return c*uLamp*(ground>.5?1.:.42+.40*N.y);}
vec3 far(vec3 d){return textureLod(tEnv,normalize(vec3(d.x,max(d.y,.015),d.z)),3.5).rgb;}
vec3 hazed(vec3 c,vec3 P){vec3 d=P-uEye;float l=length(d);d/=l;float h=max(uEye.y,0.)-0.,k=uHaze.y,y=d.y*l;float through=l*exp(-h*k)*(abs(y*k)>1e-3?(1.-exp(-y*k))/(y*k):1.);return mix(c,far(d),1.-exp(-max(through,0.)*uHaze.x));}
vec2 dfg(float nv,float r){vec4 q=r*vec4(-1,-.0275,-.572,.022)+vec4(1,.0425,1.04,-.04);float a=min(q.x*q.x,exp2(-9.28*nv))*q.x+q.y;return vec2(-1.04,1.04)*a+q.zw;}
float ggx(float nh,float a){float d=(nh*a*nh-nh)*nh+1.;return a/(PI*d*d);}
float smith(float nv,float nl,float a){return .5/max(nl*sqrt((nv-nv*a)*nv+a)+nv*sqrt((nl-nl*a)*nl+a),1e-5);}
// The sky, and what the sunlit ground and walls round about give back.
vec3 skyE(vec3 n){return shE(n)+uSunC*max(uSun.y,.0)*vec3(1.,.90,.76)*(.050+.045*(1.-abs(n.y)));}
vec3 mirror(vec3 R,float rough){return textureLod(tEnv,R,uLods*rough*(1.7-.7*rough)).rgb;}
// Finished light the way the last step wants it: squeezed below one, with the share that shines by itself.
vec4 kept(vec3 c,float own){c=min(max(c,0.),vec3(4000.));float m=max(c.r,max(c.g,c.b));return vec4(c/(1.+m),clamp(own/max(m,1e-4),0.,1.));}
`;
  const HILL = `uniform highp sampler2D tHill;uniform vec4 uHill,uHillN;
// Height at a place, and which way the land falls: tHill holds both at the corners of its squares.
vec4 hill(vec2 p){vec2 t=(p-uHill.xy)/uHill.z;t=clamp(t,vec2(0),uHillN.xy-1.);return texture(tHill,(t+.5)/uHillN.xy);}`;
  // One of many: which one, where it stands, how its wheels are turned.
  const ONE = `
uniform highp usampler2D tVis;uniform highp sampler2D tInst,tParts;uniform int uBase,uPart0;uniform vec4 uBox,uUvBox,uWind;uniform float uClock;
layout(location=0)in vec4 aP;layout(location=1)in vec3 aN;layout(location=2)in float aO;layout(location=3)in vec4 aC;layout(location=4)in vec2 aU;
vec3 turn(vec4 q,vec3 v){return v+2.*cross(q.xyz,cross(q.xyz,v)+q.w*v);}
vec3 about(vec3 v,vec3 k,float a){float c=cos(a),s=sin(a);return v*c+cross(k,v)*s+k*dot(k,v)*(1.-c);}
struct One{vec4 at,q,more,tint;};
One one(){int i=uBase+gl_InstanceID,id=int(texelFetch(tVis,ivec2(i&1023,i>>10),0).r)*4;ivec2 t=ivec2(id&1023,id>>10);return One(texelFetch(tInst,t,0),texelFetch(tInst,t+ivec2(1,0),0),texelFetch(tInst,t+ivec2(2,0),0),texelFetch(tInst,t+ivec2(3,0),0));}
void part(inout vec3 p,inout vec3 n,One o){int k=int(aP.w*65535.+.5);if(k==0)return;vec4 a=texelFetch(tParts,ivec2(0,uPart0+k),0),b=texelFetch(tParts,ivec2(1,uPart0+k),0),c=texelFetch(tParts,ivec2(2,uPart0+k),0);
 float w=a.w<1.5?o.more.x/max(b.w,.02):o.more.w*uClock*b.w*14.;p=about(p-a.xyz,b.xyz,w);n=about(n,b.xyz,w);if(c.x>.5){p=about(p,vec3(0,1,0),o.more.y);n=about(n,vec3(0,1,0),o.more.y);}p+=a.xyz;}
// Leaves and thin twigs move in the wind, more of them the higher they are.
vec3 blown(vec3 P,vec3 at,float leaf){if(uWind.w<=0.)return P;float h=max(P.y-at.y,0.),g=vnoise(P.xz*.035+uClock*uWind.xz*.12),k=uWind.w*(.35+g);vec3 d=vec3(uWind.x,0.,uWind.z);
 P+=d*k*h*h*.0011*(1.+.35*sin(uClock*1.7+at.x+at.z));if(leaf>.5){vec3 s=sin(uClock*vec3(5.1,6.7,4.3)+P*vec3(3.1,2.3,2.7)+at.zxy);P+=s*(.012+.030*k);}return P;}
`;
  const VN = `float vnoise(vec2 p){vec2 i=floor(p),f=p-i;f=f*f*(3.-2.*f);ivec2 c=ivec2(i);return mix(mix(rnd(ivec3(c,7)).x,rnd(ivec3(c+ivec2(1,0),7)).x,f.x),mix(rnd(ivec3(c+ivec2(0,1),7)).x,rnd(ivec3(c+ivec2(1,1),7)).x,f.x),f.y);}
`;

  S.manyV = NOISE + VN + ONE + `uniform mat4 uVP;uniform highp sampler2D tMats;uniform int uMat0;out vec3 vW,vN,vC;out vec2 vU;out float vA;flat out int vM;flat out vec4 vI;
#ifdef WET
out vec3 vP,vNo;flat out vec4 vQ;
#endif
void main(){One o=one();vec3 p=aP.xyz*uBox.w+uBox.xyz,n=aN;part(p,n,o);
#ifdef WET
 vP=p*o.at.w;vNo=n;vQ=o.q;
#endif
 int m=int(aC.w*255.+.5);vM=uMat0+m;vec3 P=o.at.xyz+turn(o.q,p*o.at.w);vN=turn(o.q,n);
#ifdef PLANT
 P=blown(P,o.at.xyz,texelFetch(tMats,ivec2(3+(vM>>13)*4,vM&8191),0).x);
#endif
 vW=P;vC=mix(aC.rgb/12.92,pow((aC.rgb+.055)/1.055,vec3(2.4)),step(.04045,aC.rgb));if(o.tint.w>.5&&texelFetch(tMats,ivec2(3+(vM>>13)*4,vM&8191),0).y>.5)vC=o.tint.rgb;vU=aU*uUvBox.z+uUvBox.xy;vA=aO;vI=vec4(o.more.zw,o.at.xz);gl_Position=uVP*vec4(P,1.);}`;

  // What shines from below in something smooth: the ground beside it, in its own
  // colour and with the shadows on it.
  const BELOW = `uniform highp usampler2D tPaint;uniform vec4 uPaintR;
vec3 soilOf(vec2 p){ivec2 n=textureSize(tPaint,0),c=clamp(ivec2((p-uPaintR.xy)/uPaintR.z),ivec2(0),n-1);int k=int(texelFetch(tPaint,c,0).r);return k==0?vec3(.075,.095,.030):k==1?vec3(.115,.115,.045):k==2?vec3(.140,.100,.065):k==3?vec3(.44,.37,.26):k==4?vec3(.25,.24,.22):k==5?vec3(.29,.28,.26):k==6?vec3(.10,.10,.10):k==7?vec3(.32,.29,.25):k==8?vec3(.10,.10,.04):k==9?vec3(.33,.325,.31):vec3(.045,.045,.020);}
vec3 shine(vec3 P,vec3 R,float rough){vec3 c=mirror(vec3(R.x,max(R.y,-.02-rough*.3),R.z),rough);float w=smoothstep(.04+rough*.4,-.08-rough*.5,R.y);if(w<=0.)return c;float h=max(P.y-hill(P.xz).x,.02),t=min(h/max(-R.y,.02),60.);vec3 q=P+R*t;q.y=P.y-h;float near_=exp(-t*1.3);vec3 e=(skyE(vec3(0,1,0))*(1.-.72*near_)+uSunC*max(uSun.y,0.)*sunSeen(q,vec3(0,1,0)))+pool(q,vec3(0,1,0),1.);return mix(c,soilOf(q.xz)*e/PI,w);}
`;
  S.manyF = NOISE + AIR + HILL + BELOW + `
#ifdef WET
uniform sampler2D tWetA,tWetB;
#define tDetail tWetA
#define tSlope tWetB
` + BV.RINGS + BV.RUNS + `
in vec3 vP,vNo;flat in vec4 vQ;vec3 turn(vec4 q,vec3 v){return v+2.*cross(q.xyz,cross(q.xyz,v)+q.w*v);}
#endif
in vec3 vW,vN,vC;in vec2 vU;in float vA;flat in int vM;flat in vec4 vI;out vec4 o;
uniform highp sampler2D tMats;uniform sampler2DArray tTileC,tTileR,tTileN;uniform float uClear,uGround;uniform vec4 uCarLamps;
void main(){
 vec4 m0=texelFetch(tMats,ivec2(0+(vM>>13)*4,vM&8191),0),m1=texelFetch(tMats,ivec2(1+(vM>>13)*4,vM&8191),0),m2=texelFetch(tMats,ivec2(2+(vM>>13)*4,vM&8191),0),m3=texelFetch(tMats,ivec2(3+(vM>>13)*4,vM&8191),0);
 vec3 E=uEye-vW,v=normalize(E),N=normalize(vN),alb=vC;float rough=m0.x,metal=m0.y,coat=m0.z,ao=vA,glass=m0.w,far_=length(E);bool leaf=m3.x>.5;
 if((m2.w>.5||leaf)&&dot(N,v)<0.)N=-N;vec3 G=N;
 if(m2.x>=0.){
  vec3 t=vec3(vU*m2.y,m2.x);vec4 c=texture(tTileC,t);if(m3.z>0.){
   // In the small copies of a picture leaf and gap run together and all of it
   // would fall below the edge: the farther off, the more counts as leaf.
   vec2 q=vU*m2.y*512.,x=dFdx(q),y=dFdy(q);float lod=max(0.,.5*log2(max(max(dot(x,x),dot(y,y)),1e-6)));if(c.a*(1.+lod*.6)<m3.z)discard;}vec4 r=texture(tTileR,t);vec3 b=texture(tTileN,t).xyz*2.-1.;alb*=c.rgb;rough=clamp(rough*r.g,.04,1.);metal*=r.b;
  vec3 dp=dFdx(vW),dq=dFdy(vW);vec2 du=dFdx(vU),dv=dFdy(vU);vec3 a=cross(dq,N),e=cross(N,dp),T=a*du.x+e*dv.x,B=a*du.y+e*dv.y;float k=inversesqrt(max(max(dot(T,T),dot(B,B)),1e-20));b.xy*=m2.z;N=normalize(mat3(T*k,-B*k,N)*b);
 }
 vec3 Nc=G;float cr=.03,dull=1.,film=0.,stands=0.;
#ifdef WET
 // Rain, as on a piece alone (rain.js): what is porous soaks it up and shines, on
 // the rest it stands in drops and runs; where little sky is seen it stays dry.
 float up=clamp(G.y,0.,1.);{
  float open=smoothstep(.14,.40,vA),por=leaf?0.:smoothstep(.42,.66,rough)*(1.-metal)*(1.-coat)*(glass>.5?0.:1.),hi=.5;vec4 z_=texture(tDetail,(up>.5?vW.xz:abs(G.x)>abs(G.z)?vW.zy:vW.xy)*.23);float pat=.55*z_.r+.45*z_.g;
  if(m2.x>=0.&&!leaf){hi=texture(tTileN,vec3(vU*m2.y,m2.x)).a;hi=hi>.996?.5:hi;}
  float foot=up<.5?smoothstep(.44,.08,vW.y-hill(vW.xz).x+.24*(pat-.5))*smoothstep(.02,.15,vA):0.,got=uRain.x*max(open,foot),dry=.55*pat+.22*hi,soak=smoothstep(dry,dry+.26,got*mix(.84,1.06,smoothstep(.15,.6,up))),s=soak*por;
  if(leaf){alb*=mix(1.,.82,got);rough=mix(rough,.36,got*.7);}
  alb*=mix(vec3(1.),vec3(.44)/(1.-.56*min(alb,vec3(1.))),s);float level=smoothstep(.90,.99,up);rough=mix(rough,mix(.52,.35,level),s);film=s*smoothstep(.50,.90,got)*mix(.16,1.,smoothstep(.55,.98,up))*mix(smoothstep(-.02,.42,dot(G,v)),1.,level);
  if(up>.93&&por>.01)stands=pooled(vW.xz,.17*hi-.30*(1.-vA),got)*smoothstep(.985,.998,up)*smoothstep(0.,.3,por);
  float w=max(stands,film*.85);if(w>.002){vec3 e=normalize(mix(normalize(mix(N,G,.80)),G,stands));if(up>.9&&far_<34.)e=normalize(e+vec3(-1,0,-1)*ringed(vW.xz).xxy*max(stands,.30*film));
   Nc=normalize(mix(Nc,e,w));coat=mix(coat,.55,w);cr=mix(cr,mix(.115,.022,stands),w);N=normalize(mix(N,G,stands*.6));dull=1.-.85*w;alb*=1.-.20*stands;}
  float slick=leaf?0.:(1.-por)*smoothstep(.04,.45,got)*smoothstep(40.,22.,far_);
  if(slick>.01){
   vec3 ln=normalize(vNo),tw=ln*ln;tw*=tw;tw/=tw.x+tw.y+tw.z;vec3 q=vP*5.263;float afar=smoothstep(9.,30.,max(length(dFdx(q)),length(dFdy(q)))*1024.);{float k=afar*.34*slick;coat=mix(coat,1.,k);cr=mix(cr,.17,k);}vec4 r=texture(tDetail,q.zy)*tw.x+texture(tDetail,q.xz)*tw.y+texture(tDetail,q.xy)*tw.z;float x=r.a-1.+slick*mix(.80,.62,smoothstep(.3,.8,up));
   if(x>0.&&r.a>.05){vec2 a=texture(tSlope,q.zy).zw*2.-1.,b=texture(tSlope,q.xz).zw*2.-1.,e=texture(tSlope,q.xy).zw*2.-1.;vec3 g=vec3(0,a.y,a.x)*tw.x+vec3(b.x,0,b.y)*tw.y+vec3(e.x,e.y,0)*tw.z;float d2=dot(g,g),grow=clamp(x*7.,0.,1.),k=smoothstep(grow,grow*.80,d2)*(1.-afar);
    if(k>0.){vec3 t=(g-ln*dot(g,ln))/sqrt(max(grow,.05));float z=dot(t,t);Nc=normalize(mix(Nc,turn(vQ,normalize(ln*sqrt(max(1.-z*.80,.04))+t*.92)),k));coat=mix(coat,1.,k);cr=mix(cr,.015,k);alb*=mix(1.,1.10-.42*smoothstep(.55,1.,z),k);}}
   if(up<.5&&G.y>-.2&&far_<15.){vec3 A=abs(ln.x)>abs(ln.z)?vec3(0,0,1):vec3(1,0,0);vec2 z=streams(vec2(dot(vP,A),vP.y),slick*(.35+.65*uRain.y));if(z.y>0.){A=turn(vQ,normalize(A-ln*dot(A,ln)));Nc=normalize(Nc+A*z.x*.95);coat=mix(coat,1.,z.y);cr=mix(cr,.02,z.y);}}
  }
 }
#endif
 float sun=sunSeen(vW,G),nl=dot(N,uSun),nv=max(dot(N,v),1e-3),a=max(rough*rough,.002);a*=a;vec3 f0=mix(vec3(.04),alb,metal)*dull,dif=alb*(1.-metal)/PI,h=normalize(v+uSun),lamps=pool(vW,N,0.);
 if(glass>.5){dif*=.25;}
 float nl0=max(nl,0.),nh=max(dot(N,h),0.);vec3 fr=f0+(1.-f0)*pow(1.-max(dot(h,v),0.),5.);
 vec3 sky=skyE(N),c=dif*(uSunC*nl0*sun*(1.)+sky*ao+lamps*mix(.5,1.,ao));
 if(leaf){float back=max(dot(-N,uSun),0.);c+=alb/PI*vec3(1.25,1.35,.55)*(uSunC*back*sun*.75+skyE(-N)*ao*.35);}
 vec3 R=reflect(-v,N);R.y=mix(R.y,abs(R.y),.0);float so=clamp(pow(nv+ao,exp2(-16.*rough-1.))-1.+ao,0.,1.);vec2 g=dfg(nv,rough);vec3 env=rough<.6?shine(vW,R,rough):mirror(R,rough)*mix(1.,smoothstep(-.4,.15,R.y)*.75+.25,.6);
 vec3 spec=env*(f0*g.x+g.y)*so+uSunC*sun*nl0*min(ggx(nh,a)*smith(nv,max(nl0,1e-3),a),60.)*fr;
 if(coat>.01){float nv2=max(dot(Nc,v),1e-3),f=(.04+.96*pow(1.-nv2,5.))*coat,b=max(.0009,cr*cr*cr*cr);vec3 R2=reflect(-v,Nc);c*=1.-f;spec*=1.-f;spec+=shine(vW,R2,cr)*f*so+uSunC*sun*max(dot(Nc,uSun),0.)*min(ggx(max(dot(Nc,h),0.),b)*.25/max(nv2*nl0,.05),80.)*(.04+.96*pow(1.-max(dot(h,v),0.),5.))*coat;
#ifdef WET
  // Lamps by the street are seen again in it.
  if(uLamp>0.&&up>.9)spec+=pool(vW+vec3(R2.x,0.,R2.z)*2.,G,1.)*.60*max(film,stands)*f;
#endif
 }
 c+=spec;float own=0.;int fn=int(m1.w+.5);
 if(fn>0){float k=0.,seed=vI.x;
  if(fn==1)k=vI.y>1.5?uLamp:uLamp;else if(fn==9){vec3 r=rnd(ivec3(ivec2(floor(vW.xz*.31+vI.zw*.1)),int(floor(vW.y*.34))+int(seed*97.)));k=uLamp*step(r.x,.62)*(.35+.85*r.y);}
  else if(fn==8)k=.35+.65*uLamp;else if(fn==2)k=uLamp*step(.5,vI.y);else if(fn==3)k=uLamp*step(.5,vI.y);else if(fn==7)k=0.;
  vec3 e=m1.rgb*k;own=max(e.r,max(e.g,e.b));c+=e;}
 c=hazed(c,vW);if(own>0.)own*=exp(-far_*uHaze.x);
 if(uClear>.5&&glass>.5){float f=clamp(.04+.96*pow(1.-nv,5.),0.,1.),al=clamp(.30+f,0.,1.);vec4 q=kept(c+dif*0.,own);o=vec4(q.rgb,al);return;}
 o=kept(c,own);}`;

  S.manyDepthV = NOISE + VN + ONE + `uniform mat4 uVP;void main(){One o=one();vec3 p=aP.xyz*uBox.w+uBox.xyz,n=aN;part(p,n,o);vec3 P=o.at.xyz+turn(o.q,p*o.at.w);
#ifdef PLANT
 P=blown(P,o.at.xyz,0.);
#endif
 gl_Position=uVP*vec4(P,1.);}`;

  // Where something stands little of the sky reaches the ground.
  S.footV = NOISE + VN + `uniform highp usampler2D tVis;uniform highp sampler2D tInst;uniform int uBase;uniform mat4 uVP;uniform vec4 uFoot;out vec2 vL;flat out vec3 vH;out vec3 vW;
vec3 turn(vec4 q,vec3 v){return v+2.*cross(q.xyz,cross(q.xyz,v)+q.w*v);}
void main(){int i=uBase+gl_InstanceID,id=int(texelFetch(tVis,ivec2(i&1023,i>>10),0).r)*4;ivec2 t=ivec2(id&1023,id>>10);vec4 a=texelFetch(tInst,t,0),q=texelFetch(tInst,t+ivec2(1,0),0),b=uFoot;
 vec2 h=b.zw*a.w;float w=clamp(min(h.x,h.y)*1.1,.12,5.);vec2 s=vec2(gl_VertexID==1||gl_VertexID==2||gl_VertexID==4?1.:-1.,gl_VertexID==2||gl_VertexID==4||gl_VertexID==5?1.:-1.),l=s*(h+w);vL=l;vH=vec3(h,w);
 vec3 P=a.xyz+turn(q,vec3(b.x*a.w+l.x,.02,b.y*a.w+l.y));vW=P;gl_Position=uVP*vec4(P,1.);}`;
  S.footF = `in vec2 vL;flat in vec3 vH;in vec3 vW;out vec4 o;uniform float uK;void main(){vec2 q=abs(vL)-vH.xy;float d=length(max(q,0.))+min(max(q.x,q.y),0.),k=1.-smoothstep(-vH.z*.6,vH.z,d);o=vec4(0,0,0,uK*k*k);}`;

  // ---- the land
  S.landscapeV = HILL + `uniform mat4 uVP;out vec3 vW;void main(){
 ivec2 n=ivec2(uHillN.xy)+1;int q=gl_VertexID/6,v=gl_VertexID%6;ivec2 c=ivec2(q%n.x,q/n.x)+ivec2(v==1||v==2||v==4?1:0,v==2||v==4||v==5?1:0);
 vec2 g=vec2(c)-1.;vec2 p=uHill.xy+g*uHill.z;float out_=0.;if(c.x==0)p.x-=uHill.w,out_=1.;if(c.x==n.x)p.x+=uHill.w,out_=1.;if(c.y==0)p.y-=uHill.w,out_=1.;if(c.y==n.y)p.y+=uHill.w,out_=1.;
 vec4 h=texelFetch(tHill,clamp(c-1,ivec2(0),n-2),0);vW=vec3(p.x,out_>.5?h.x-.02*0.:h.x,p.y);gl_Position=uVP*vec4(vW,1.);}`;
  // Kinds of ground: 0 lawn, 1 meadow, 2 earth, 3 sand, 4 rock, 5 slabs, 6 asphalt, 7 gravel, 8 field, 9 concrete, 10 forest floor.
  const GROUND = `
uniform sampler2D tStones,tMacro,tTurf;uniform highp usampler2D tPaint;uniform vec4 uPaintR;
vec3 lawn(vec2 p){float a=vn(vec3(p*.11,1.)),b=vn(vec3(p*.47,5.)),c=vn(vec3(p*1.9,9.)),e=vn(vec3(p*.023,2.));return mix(vec3(.046,.078,.020),vec3(.104,.114,.044),clamp(a*.7+e*.8-.42,0.,1.))*(.66+.36*b+.30*c);}
vec4 many(sampler2D t,vec2 q,vec2 x,vec2 y,float k){float i=floor(k),f=smoothstep(.3,.7,k-i);return mix(textureGrad(t,q+.37*vec2(i*1.7,i*i*.61),x,y),textureGrad(t,q+.37*vec2((i+1.)*1.7,(i+1.)*(i+1.)*.61),x,y),f);}
struct Soil{vec3 alb,n;float rough,pits,low;};
vec2 dx,dy;float wide,shift,dist;vec3 toEye;
Soil soil(int k,vec2 p,vec4 m){
 Soil s=Soil(vec3(.2),vec3(0,1,0),.9,1.,.5);float close=clamp(1.-wide*30.,0.,1.);
 if(k<2||k==8||k==10){
  float T=k==1?2.2:1.5,H=k==1?.10:.050;vec2 q=p/T,gx=dx/T,gy=dy/T;float near_=clamp(1.-wide*42.,0.,1.);vec4 g=vec4(.5);
  if(near_>.01&&toEye.y>0.){vec2 go=-toEye.xz/max(toEye.y,.10)*H/T;float j=ign(gl_FragCoord.xy+uSeed*19.);for(int i=0;i<8;i++){float d=(float(i)+j)/8.;g=many(tTurf,q+go*d*near_,gx,gy,shift);if(g.g>1.-d)break;}}else g=many(tTurf,q,gx,gy,shift);
  vec3 c=lawn(p);if(k==1)c=mix(c,vec3(.150,.135,.058),.45+.3*vn(vec3(p*.3,4.)))*1.05;
  if(k==8){float row=.5+.5*sin(p.x*7.5);c=mix(vec3(.085,.055,.034),mix(vec3(.075,.105,.024),vec3(.24,.18,.07),smoothstep(.35,.65,vn(vec3(p*.004,8.)))),mix(.65,smoothstep(.25,.6,row),clamp(1.-wide*1.4,0.,1.)));}
  if(k==10)c=mix(vec3(.050,.036,.022),vec3(.040,.052,.020),vn(vec3(p*.5,6.)))*(.7+.6*vn(vec3(p*3.,2.)));
  c*=mix(1.,g.r*2.05,.35+.65*clamp(1.-wide*14.,0.,1.))*(1.+.10*(m.r-.5));vec2 t=(1.-g.ba*2.)*.8*near_;s.alb=c;s.n=normalize(vec3(t.x,1.,t.y));s.rough=.85;s.pits=mix(.80,mix(.38,1.12,g.g),clamp(1.-wide*20.,0.,1.));s.low=.9;return s;}
 if(k==5||k==9){
  vec2 z=k==5?vec2(.6,.4):vec2(3.,3.),q=p/z;float r=floor(q.y);if(k==5)q.x+=.5*mod(r,2.);vec2 i=floor(q),e=(.5-abs(fract(q)-.5))*z,w=max(vec2(abs(dx.x)+abs(dy.x),abs(dx.y)+abs(dy.y)),1e-4),g=(1.-smoothstep(.0025-w*.6,.0025+w*.6,e))*min(vec2(1.),.0065/w);float joint=max(g.x,g.y),seen_=1.-smoothstep(.25,1.,max(w.x/z.x,w.y/z.y));vec3 h=rnd(ivec3(ivec2(i),41));
  vec4 t=many(tStones,p/.62,dx/.62,dy/.62,shift);float mean=textureLod(tStones,vec2(.5),12.).r;s.alb=(k==5?vec3(.300,.290,.268):vec3(.33,.325,.31))*(1.+seen_*(vec3(.30,.29,.27)*(h.x-.5)+vec3(.05,0.,-.05)*(h.y-.5)))*mix(1.,t.r/mean,.22)*mix(.74,1.22,m.r);
  s.alb=mix(s.alb,vec3(.050,.050,.038),joint*.80)*(1.-.22*smoothstep(.030,.0,min(e.x,e.y))*close);s.rough=mix(.74,.92,joint);s.pits=1.-.35*joint;vec2 a=(1.-t.ba*2.)*.25+(h.yz-.5)*.012*seen_;s.n=normalize(vec3(a.x,1.,a.y));s.low=m.b+(t.g-.35)*.05*close;return s;}
 float T=k==7?2.3:k==3?.35:k==6?.9:3.1;vec4 t=many(tStones,p/T,dx/T,dy/T,shift);float mean=textureLod(tStones,vec2(.5),12.).r,z=t.r/mean;vec2 a=1.-t.ba*2.;
 if(k==6){s.alb=vec3(.105,.104,.102)*z*mix(.70,1.30,m.r)*(1.-.5*m.g);s.rough=.68;s.pits=mix(1.,.50+.62*t.g,close);a*=1.25;s.low=m.b+(t.g-.35)*.05*close;}
 else if(k==7){s.alb=vec3(.330,.300,.255)*mix(1.,z,.8)*mix(.8,1.16,m.r);s.pits=mix(1.,.45+.75*t.g,close);a*=1.6;}
 else if(k==3){float d=vn(vec3(p*.35,3.)),r=.5+.5*sin(dot(p,vec2(5.2,2.1))+4.*vn(vec3(p*.6,7.)));s.alb=vec3(.46,.385,.27)*mix(1.,z,.25)*(.88+.2*d)*mix(1.,.93+.1*r,clamp(1.-wide*4.,0.,1.));a=a*.35+vec2(.10,.04)*cos(dot(p,vec2(5.2,2.1))+4.*vn(vec3(p*.6,7.)))*clamp(1.-wide*3.,0.,1.);s.low=.8;}
 else if(k==4){float d=vn(vec3(p*.22,3.)),e=vn(vec3(p*1.4,8.));s.alb=mix(vec3(.20,.19,.175),vec3(.31,.295,.27),d)*(.7+.5*e)*mix(1.,z,.45);s.pits=mix(1.,.5+.6*t.g,close);a*=1.5;s.low=.8;}
 else{float d=vn(vec3(p*.4,3.));s.alb=mix(vec3(.115,.078,.050),vec3(.175,.125,.080),d)*mix(1.,z,.55)*(.8+.4*vn(vec3(p*2.4,5.)));s.pits=mix(1.,.55+.6*t.g,close);a*=1.2;s.low=m.b+(t.g-.35)*.05*close;}
 s.n=normalize(vec3(a.x,1.,a.y));return s;}
int kindAt(ivec2 c){ivec2 n=textureSize(tPaint,0);return int(texelFetch(tPaint,clamp(c,ivec2(0),n-1),0).r);}
`;
  S.landscapeF = NOISE + AIR + HILL + '\n#ifdef WET\n' + BV.RINGS + '\n#endif\n' + GROUND + `in vec3 vW;out vec4 o;uniform float uWater;
void main(){
 vec2 p=vW.xz;dx=dFdx(p);dy=dFdy(p);wide=length(dx)+length(dy);vec3 E=uEye-vW;dist=length(E);toEye=E/dist;vec4 hl=hill(p);vec3 up=normalize(vec3(-hl.y,1.,-hl.z));
 vec4 m=textureGrad(tMacro,p/26.,dx/26.,dy/26.);shift=textureGrad(tMacro,p/71.+vec2(.3,.1),dx/71.,dy/71.).b*7.;
 // The two kinds that count most here; where they meet the border is ragged.
 vec2 q=(p-uPaintR.xy)/uPaintR.z-.5,f=fract(q);ivec2 ce=ivec2(floor(q));float w[4];int k[4];w[0]=(1.-f.x)*(1.-f.y);w[1]=f.x*(1.-f.y);w[2]=(1.-f.x)*f.y;w[3]=f.x*f.y;int A=0,B=0;float a=-1.,b=-1.;
 for(int i=0;i<4;i++)k[i]=kindAt(ce+ivec2(i&1,i>>1));for(int i=0;i<4;i++){float s=0.;for(int j=0;j<4;j++)if(k[j]==k[i])s+=w[j];if(k[i]==A&&a>=0.)continue;if(s>a){B=A;b=a;A=k[i];a=s;}else if(k[i]!=A&&s>b){B=k[i];b=s;}}
 float rag=(vn(vec3(p*1.3,2.))-.5)*.30+(vn(vec3(p*5.,4.))-.5)*.18*clamp(1.-wide*3.,0.,1.),t=b<0.?0.:clamp((b-a+rag)*4.+.5,0.,1.);if((t>.5?B:A)==11)discard;if(A==11){A=B;t=0.;}else if(B==11)t=0.;
 // Steep places lose their grass.
 float steep=smoothstep(.80,.70,up.y+.08*(vn(vec3(p*.4,6.))-.5));Soil s=soil(A,p,m);if(t>.01){Soil r=soil(B,p,m);s.alb=mix(s.alb,r.alb,t);s.n=normalize(mix(s.n,r.n,t));s.rough=mix(s.rough,r.rough,t);s.pits=mix(s.pits,r.pits,t);s.low=mix(s.low,r.low,t);}
 if(steep>.01&&A!=4){Soil r=soil(4,p,m);s.alb=mix(s.alb,r.alb,steep);s.n=normalize(mix(s.n,r.n,steep));s.pits=mix(s.pits,r.pits,steep);}
 // At the water's edge the ground is wet.
 float shore=uWater>-900.?smoothstep(.35,.0,vW.y-uWater):0.,wet=max(uWet,shore),pool_=smoothstep(.425+.03*uWet,.405+.03*uWet,s.low)*step(.01,uWet)*smoothstep(.985,.998,up.y),damp=max(pool_,wet*smoothstep(1.0,.44,s.low));damp=max(damp,shore);
 vec3 T=normalize(vec3(1.,-up.x/up.y,0.)),Bt=normalize(cross(T,up)),N=normalize(T*s.n.x+up*s.n.y-Bt*s.n.z),v=toEye;
 s.alb*=mix(1.,.44,damp);s.rough=mix(s.rough,.24,damp*.8);N=normalize(mix(N,up,max(pool_,damp*.35)));
#ifdef WET
 if(pool_>.05&&dist<34.)N=normalize(N+vec3(-1,0,-1)*ringed(p).xxy*pool_);
#endif
 float pits=mix(s.pits,1.,pool_);
 float sun=sunSeen(vW,up),nl=max(dot(N,uSun),0.),nv=max(dot(N,v),.02);vec3 c=s.alb/PI*(uSunC*nl*sun*mix(1.,pits,.55)+skyE(N)*pits+pool(vW,N,1.)*pits);
 vec3 R=reflect(-v,N);R.y=abs(R.y);float f0=.04,r=s.rough;vec2 g=dfg(nv,r);float gls=mix(.15,1.,damp);c+=mirror(R,r)*(f0*g.x+g.y)*gls*mix(pits,1.,.4);
 if(uLamp>0.&&damp>.05)c+=pool(vW+vec3(R.x,0.,R.z)*2.,N,1.)*.10*damp*(f0+(1.-f0)*pow(1.-nv,4.))*6.;
 vec3 h=normalize(v+uSun);float al=max(r*r,.03);al*=al;c+=uSunC*nl*sun*min(ggx(max(dot(N,h),0.),al)*smith(nv,max(nl,1e-3),al),30.)*(f0+(1.-f0)*pow(1.-max(dot(h,v),0.),5.))*mix(.10,1.,damp);
 o=kept(hazed(c,vW),0.);}`;

  // ---- water: waves from one picture that repeats, the sky in them, the ground through them
  S.seaV = `uniform mat4 uVP;uniform vec4 uSeaR;out vec3 vW;void main(){vec2 p=vec2(gl_VertexID==1||gl_VertexID==2||gl_VertexID==4?1.:-1.,gl_VertexID==2||gl_VertexID==4||gl_VertexID==5?1.:-1.);vW=vec3(uSeaR.x+p.x*uSeaR.z,uSeaR.w,uSeaR.y+p.y*uSeaR.z);gl_Position=uVP*vec4(vW,1.);}`;
  S.seaF = NOISE + AIR + HILL + `in vec3 vW;out vec4 o;uniform sampler2D tWaves;uniform vec4 uRough;
vec2 wave(vec2 p,float T,vec2 go,out float v){vec2 q=p/T+go*uTime/T;vec4 t=texture(tWaves,q);v=t.z-dot(t.xy,t.xy);return t.xy;}
void main(){
 vec3 E=uEye-vW;float d=length(E);vec3 v=E/d;vec4 h=hill(vW.xz);bool out_=any(lessThan(vW.xz,uHill.xy))||any(greaterThan(vW.xz,uHill.xy+uHill.z*(uHillN.xy-1.)));float deep=out_?20.:max(uSeaR_y(vW.y,h.x),0.);
 // The picture of the waves repeats; bent a little, turned and stronger here and
 // weaker there it is not seen to.
 vec2 wp=vW.xz+9.*(vec2(vn(vec3(vW.xz*.011,3.)),vn(vec3(vW.xz*.011,8.)))-.5);float gust=.55+.9*vn(vec3(vW.xz*.0065+uTime*.004,2.));mat2 r1=mat2(.921,.389,-.389,.921),r2=mat2(-.292,.956,-.956,-.292),r3=mat2(.731,.682,-.682,.731);
 float a,b,c,e;vec2 s=transpose(r1)*wave(r1*wp,31.,vec2(1.2,.5),a)*.050*clamp(1.6-d/900.,.25,1.)+transpose(r2)*wave(r2*wp,7.3,vec2(-.55,.75),b)*.052+transpose(r3)*wave(r3*wp,2.37,vec2(.35,.40),c)*.035*clamp(1.-d/90.,0.,1.)+transpose(r2)*wave(r2*wp,137.,vec2(1.9,-.8),e)*.030*smoothstep(60.,400.,d);s*=gust*uRough.x*smoothstep(0.,.8,deep+.15);
 float var=(max(a,0.)*.003+max(b,0.)*.0025+.0016)*gust*uRough.x*uRough.x+.0004;vec3 N=normalize(vec3(-s.x,1.,-s.y));float nv=max(dot(N,v),.02),F=.02+.98*pow(1.-nv,5.)*(1./(1.+18.*var*0.));
 vec3 R=reflect(-v,N);R.y=abs(R.y)+.02;float sun=sunSeen(vW,vec3(0,1,0));vec3 sky=mirror(normalize(R),clamp(sqrt(var)*2.2,.02,.35));
 vec3 hf=normalize(v+uSun);float al=clamp(var*3.,.0006,.05),sp=min(ggx(max(dot(N,hf),0.),al)*.25/max(nv,.06),400.);vec3 c0=sky*F+uSunC*sun*max(uSun.y,0.)*sp*(.02+.98*pow(1.-max(dot(hf,v),0.),5.));
 vec3 body=(shE(vec3(0,1,0))+uSunC*max(uSun.y,0.)*sun)*vec3(.010,.032,.036)/PI*1.6;vec3 thr=exp(-vec3(1.1,.42,.36)*deep*(1.+.6/max(v.y,.15)));float al_=1.-dot(thr,vec3(.33));
 // Foam where it meets the land.
 float line_=deep-.10-.10*sin(uTime*.7+vn(vec3(vW.xz*.12,1.))*9.),fo=smoothstep(.16,.0,abs(line_))*smoothstep(.35,.7,vn(vec3(vW.xz*2.6,uTime*.35))+.25*vn(vec3(vW.xz*9.,uTime*.6)))*(out_?0.:1.);
 vec3 col=c0+body*al_+pool(vW,vec3(0,1,0),1.)*.02;col=mix(col,vec3(.75)/PI*(shE(vec3(0,1,0))+uSunC*max(uSun.y,0.)*sun),fo*.8);float A=max(clamp(F+al_*(1.-F),0.,1.),fo*.8);vec4 q=kept(hazed(col/max(A,1e-3),vW),0.);o=vec4(q.rgb*A,A);}`.replace('uSeaR_y(vW.y,h.x)', 'vW.y-h.x');

  // Rain as short strokes round the eye, all falling in one block that repeats.
  S.rainV = NOISE + `uniform mat4 uVP;uniform vec3 uEye;uniform float uTime,uPix;uniform vec4 uRain;out float vK;out vec2 vS;void main(){vec3 r=rnd(ivec3(gl_InstanceID,3,9)),B=vec3(22.,14.,22.);float v=8.5+2.5*r.y;vec3 p=vec3(r.x*B.x,r.y*B.y-uTime*v,r.z*B.z)+vec3(.10,0,.06)*uTime*v;p=mod(p-uEye+B*.5,B)-B*.5;
 vec3 d=normalize(vec3(.10,-1.,.06)),s=normalize(cross(d,p));float w=max(.0007+.0005*r.x,.42*uPix*length(p));bool e=gl_VertexID==1||gl_VertexID==2||gl_VertexID==4,u=gl_VertexID==2||gl_VertexID==4||gl_VertexID==5;vec3 P=uEye+p+s*(e?w:-w)+d*(u?.30:0.);vS=vec2(e?1.:-1.,u?1.:-1.);vK=smoothstep(11.,5.,length(p))*smoothstep(.4,1.2,length(p))*pow(.0008/w,.62)*step(r.y,uRain.y+.001);gl_Position=uVP*vec4(P,1.);}`;
  S.rainF = `in float vK;in vec2 vS;out vec4 o;uniform vec3 uSH0;void main(){vec2 q=max(1.-vS*vS,0.);vec3 c=uSH0*.62;float m=max(c.r,max(c.g,c.b));o=vec4(c/(1.+m),.50*vK*q.x*sqrt(q.y));}`;

  // The pools of light under lamps, seen from above.
  S.splatV = `uniform highp sampler2D tLamps;uniform vec4 uR;uniform int uFrom;out vec2 vL;flat out vec4 vC,vK;void main(){int i=gl_InstanceID+uFrom;vec4 a=texelFetch(tLamps,ivec2(0,i),0),c=texelFetch(tLamps,ivec2(1,i),0),k=texelFetch(tLamps,ivec2(2,i),0);vec2 q=vec2(gl_VertexID==1||gl_VertexID==2||gl_VertexID==4?1.:-1.,gl_VertexID==2||gl_VertexID==4||gl_VertexID==5?1.:-1.);
 vec2 p=q*a.w;vL=p;vC=c;vK=vec4(k.xyz,a.z);if(c.w>.5){p=vec2(k.x,k.y)*(q.y*.5+.5)*a.w+vec2(k.y,-k.x)*q.x*a.w*.42;vL=vec2(q.x*a.w*.42,(q.y*.5+.5)*a.w);vK.w=a.w;}gl_Position=vec4((a.xy+p-uR.xy)/uR.zw*2.,0.,1.);}`;
  S.splatF = `in vec2 vL;flat in vec4 vC,vK;out vec4 o;void main(){if(vC.w>.5){float z=vL.y+1.,x=vL.x/z,far=z/vK.w;float k=exp(-x*x*9.)*smoothstep(0.,3.,z)*smoothstep(1.,.25,far)/(1.+z*z*.012);o=vec4(vC.rgb*k,1.);return;}
 float h=vK.w,r=dot(vL,vL),k=h/pow(h*h+r,1.5);float e=smoothstep(1.,.7,sqrt(r)/(h*4.2));o=vec4(vC.rgb*k*e,1.);}`;

  S.nothingF = `void main(){}`;
  // The sky, with stars and the moon at night.
  S.heavenV = `uniform vec3 uRight,uUp,uDir;uniform float uZ;out vec3 vD;void main(){vec2 p=vec2(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.);vD=uDir+uRight*p.x+uUp*p.y;gl_Position=vec4(p,uZ,1.);}`;
  S.heavenF = S.skyF.replace('void main(){', `uniform float uStars;uniform vec3 uMoon;
vec3 stars(vec3 d){vec3 q=d*150.,i=floor(q),c=vec3(0);vec3 r=rnd(ivec3(i));if(r.x>.985){vec3 at=i+.5+(vec3(r.y,r.z,fract(r.x*999.))-.5)*.5;float l=length(cross(d,at))/1.;c+=vec3(.8+.4*r.y,.9,1.2-.3*r.y)*smoothstep(.20,.0,l)*pow(r.z,6.)*2.2;}return c;}
void main(){`).replace('float m=max(c.r,max(c.g,c.b));c*=uOutW;', `if(uStars>0.){float cl=smoothstep(.12,.0,max(c.r,c.b)*0.);c+=stars(d)*uStars*smoothstep(.02,.2,d.y)*cl;float k=dot(d,uMoon);c+=vec3(.92,.95,1.)*uStars*(smoothstep(.99990,.99993,k)*3.+.05*pow(max(k,0.),900.)+.012*pow(max(k,0.),60.));}
 float m=max(c.r,max(c.g,c.b));c*=uOutW;`).replace('o=vec4(c,ENV==2?max(m-uSunC.r*2.,0.)*.02:0.);', 'o=vec4(c/(1.+max(c.r,max(c.g,c.b))),ENV==2?clamp(max(m-uSunC.r*2.,0.)*.02/max(m,1e-4),0.,1.):0.);');
})();
