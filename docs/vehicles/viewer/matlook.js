// Materials of the library on a model: up to eight layers, each a surface that
// is drawn by sums (matgl.js) or a set of pictures, laid on from all sides in
// their true size, so nothing stretches and no seam shows. What lies where is
// told by the shape itself: its edges, its hollows, what looks up, what is near
// the ground, and noise. All of it is lit once, by the light of the page.
'use strict';
(() => {
  const BV = window.BV, S = BV.S, { NOISE, LIGHT } = S.BITS, ROWS = 10, MOST = 8;

  // ---- where a place lies: in the model, or in its own part of it
  const TURN = 'vec3 turnBy(vec4 q,vec3 v){return v+2.*cross(q.xyz,cross(q.xyz,v)+q.w*v);}\n';
  const LAY = `
uniform highp sampler2DArray tMatB;uniform vec4 uL[${ROWS * MOST}];uniform int uN;uniform vec4 uReal;uniform vec2 uMap;
// The three sides a place is looked at from, and how much each of them counts.
vec3 sides(vec3 n){vec3 w=abs(n);w*=w;w*=w*w;w/=w.x+w.y+w.z;w=max(w-.02,0.);return w/(w.x+w.y+w.z);}
// Seen from outside, so nothing is a mirror of itself, and each side starts at
// another place; rows go on round the corner.
vec2 flat_(int k,vec3 p,vec3 m){return k==0?vec2(m.x<0.?p.z:-p.z,p.y):k==1?vec2(p.x,m.y<0.?p.z:-p.z):vec2(m.z<0.?-p.x:p.x,p.y);}
vec2 start(int k,vec3 m){return k==0?vec2(m.x<0.?.62:.37,0):k==1?vec2(m.y<0.?.71:.23,m.y<0.?.12:.58):vec2(m.z<0.?.81:0.,0);}
vec3 back_(int k,vec2 l,vec3 m){return k==0?vec3(0,l.y,m.x<0.?l.x:-l.x):k==1?vec3(l.x,0,m.y<0.?l.y:-l.y):vec3(m.z<0.?-l.x:l.x,l.y,0);}
`;
  S.lookV = S.carV.replace('void main(){\n vec3 q=aP;', TURN + LAY + `
layout(location=3)in vec4 aT;layout(location=4)in vec4 aF;out vec3 vT;flat out vec4 vF;
// Fine meshes are really raised by the height of what lies on them.
uniform vec3 uBoxY;
// What has waves (way 3) goes up and down, and its sides go with it.
float waves(){vec4 k=uL[0];mat2 R=mat2(k.y,k.z,-k.z,k.y);return (textureLod(tMatB,vec3(R*(flat_(1,aP*uReal.x,vec3(0,1,0))*k.x),0.),uReal.z).z-.5)*uL[6].x/uReal.x*uReal.y*clamp(aP.y/(uBoxY.x*2.2),0.,1.);}
float raised(){float h=0.;vec3 n=aN.xyz;for(int i=0;i<uN&&i<4;i++){vec4 k=uL[i*${ROWS}],m=uL[i*${ROWS}+3];if(i>0&&m.x<.5)continue;int way=int(k.w);float a=0.;
  if(way==2)a=textureLod(tMatB,vec3(mat2(k.y,k.z,-k.z,k.y)*(aU.zw*uMap*uReal.x)*k.x,float(i)),uReal.z).z;
  else{vec3 p=(way==1?aT.xyz:aP)*uReal.x,m=way==1?turnBy(aF,n):n,w=sides(m);mat2 R=mat2(k.y,k.z,-k.z,k.y);float sum=0.;for(int s=0;s<3;s++)if(w[s]>0.){float z=textureLod(tMatB,vec3(R*(flat_(s,p,m)*k.x+start(s,m)),float(i)),uReal.z).z,q=w[s]*(z+.15)*(z+.15)*(z+.15);a+=q*z;sum+=q;}a/=max(sum,1e-6);}
  float d=uL[i*${ROWS}+6].x;h=i==0?a*d:max(h,h+(a-.5)*d);}
 return h/uReal.x;}
void main(){
 vec3 q=aP;vT=aT.xyz;vF=aF;if(uReal.y>0.){if(int(uL[0].w)==3)q.y+=waves();else q+=normalize(aN.xyz)*raised()*uReal.y;}`);

  // Glass, water, gems: the way of the light inside is followed through the real
  // shape: bent where it goes in, thrown back or let out at every wall it meets,
  // coloured by every millimetre of the way (Beer's law), split into colours where
  // the stuff does that. What does not get out goes on: that is why gems sparkle.
  const GLASSY = BV.TREE.replace(/^.*if\(\(\(w2>>23\)&1\)==1\).*$/m, '') + `
uniform sampler2D tDirG;uniform vec4 uGlass[4];
vec3 faceN(Hit h){vec3 k=vec3(1.-h.b.x-h.b.y,h.b),a=vec3(0);for(int j=0;j<3;j++)a+=texelFetch(tDirG,ivec2(h.v[j]&1023,h.v[j]>>10),0).xyz*k[j];return normalize(a);}
float n3(vec3 p){return textureLod(tMatN,p.xy+p.z*vec2(.37,.21),3.).r*.36+textureLod(tMatN,p.yz+vec2(.4,.7)+p.x*vec2(.23,.31),3.).r*.36+textureLod(tMatN,p.zx*1.3+.2,3.).r*.28;}
// Another number for every dot and picture, without a pattern of its own.
float dice(int i){uvec3 q=uvec3(gl_FragCoord.xy,floatBitsToUint(uSeed+1.)+uint(i)*7919u);q=q*1664525u+1013904223u;q.x+=q.y*q.z;q.y+=q.z*q.x;q.z+=q.x*q.y;q^=q>>16u;q.x+=q.y*q.z;return float(q.x>>8u)/16777216.;}
vec3 through(vec3 P,vec3 N,vec3 Ng,vec3 V,float r,vec3 col,mat3 turn){
 float deep=uGlass[0].y,split=uGlass[0].z,ior=uGlass[0].w,milk=uGlass[1].w,veil=uGlass[2].x,vs=uGlass[2].y;int most=int(uGlass[2].z);bool thin=uGlass[2].w>.5;
 vec3 sig=-log(clamp(col,.0015,.9995))/deep;float e0=uBoxY.x*4e-4;vec3 amb=(shE(vec3(0,1,0))+shE(vec3(0,-1,0))+shE(vec3(1,0,0))+shE(vec3(-1,0,0)))*.25/PI+uSunC*.16/PI;
 float rt=clamp(r*1.15,.0,1.),s2=max(rt*rt*.6,.0009);
 vec3 L=vec3(0),T=split>0.?vec3(1,0,0):vec3(1);int c=0,b=0;float n=split>0.?ior-split:ior;vec3 d=refract(-V,N,1./n),p=P-Ng*e0;float cv=max(dot(N,V),.08);
 // A thin wall, as of a bubble: seen straight through both its sides.
 if(thin){d=normalize(-V-N*.05*(1.-cv));float a=exp(-milk*.5/cv);L=amb*uGlass[1].rgb*(1.-a);T=exp(-sig*deep*.5/cv)*a;p=P;}
 for(int i=0;i<24;i++){
  Hit h;vec3 tint;bool got=!thin&&meet(p,d,uBig*60.+4.,false,h,tint),end_=!got;float far=got?h.t:0.,m=far*uReal.x;vec3 op=p,od=d,W=T,q=d;
  if(got){
   if(veil>0.){float j=dice(i),dens=0.;for(int k=0;k<4;k++){vec3 y=(p+d*far*(float(k)+j)*.25)*uReal.x/vs;float a=n3(y*.31)+.22*(n3(y*1.3)-.5);dens+=smoothstep(1.-veil*.62,1.12-veil*.5,a)*.25;}float a=1.-exp(-dens*m*uGlass[3].w);L+=T*a*uGlass[3].rgb*amb;T*=1.-a;}
   if(milk>0.){float a=1.-exp(-milk*m);L+=T*a*uGlass[1].rgb*amb;T*=1.-a;}
   T*=exp(-sig*m);p+=d*h.t;q=faceN(h);if(dot(q,d)<0.)q=-q;float x=clamp(dot(q,d),0.,1.),k=1.-n*n*(1.-x*x),F=1.;W=vec3(0);
   if(k>0.){float y=sqrt(k),rs=(n*x-y)/(n*x+y),rp=(x-n*y)/(x+n*y);F=.5*(rs*rs+rp*rp);od=normalize(n*d+(y-n*x)*q);op=p+q*e0;W=T*(1.-F);}
   T*=F;d=reflect(d,q);p-=q*e0;b++;if(b>=most||max(T.r,max(T.g,T.b))<.012){L+=T*amb*.7;end_=true;}}
  if(max(W.r,max(W.g,W.b))>0.){od=turn*od;vec3 e=around((uAnim*vec4(op,1.)).xyz,od,rt);if(uSunS[0].w>0.)e+=min(uSunC*exp((dot(od,uSun)-1.)/s2)/(6.2831853*s2),vec3(70.));L+=W*e;}
  if(end_){if(split<=0.||c==2||thin)break;c++;b=0;T=c==1?vec3(0,1,0):vec3(0,0,1);n=ior+(c==2?split:0.);d=refract(-V,N,1./n);p=P-Ng*e0;}}
 return L;}
`;

  S.lookF = NOISE + LIGHT + TURN + LAY + `
in vec3 vP,vNo,vW,vM,vR,vT;in vec4 vU,vE;flat in vec4 vF;out vec4 o;
uniform vec4 uM[13],uBody[4];uniform sampler2D tGuide,tMatN;uniform highp sampler2DArray tMatA,tMatC;uniform mat4 uAnim;uniform vec4 uInner;uniform vec3 uPane,uFill[2];uniform int uMode;uniform float uIn,uCheap,uShow;uniform vec3 uBoxY;

vec3 Px,Py,Tx,Ty;vec2 Ux,Uy;
// How thick a film is here: its number says that, and how much the height changes it.
float filmOf(float x,float h){return mod(floor(x),4096.)*max(1.+fract(x)*2.2222*(h-.5),.05);}
// And how strongly it bends light: soap 1.33, oil 1.47, the oxides of metals 2 to 2.5.
float filmN(float x){return 1.+floor(x/4096.)*.05;}
struct Lay{vec3 col;float ao;vec3 g;float h;float r;float metal;float alpha;float glow;float spec;};
vec4 noiseAt(vec3 n,float size,float tall){vec3 w=sides(n),q=vec3(1,tall,1)/size;vec3 p=vP*uReal.x*q,dx=Px*q,dy=Py*q;vec4 a=vec4(0);for(int s=0;s<3;s++)if(w[s]>.01)a+=w[s]*textureGrad(tMatN,flat_(s,p,n)+start(s,n),flat_(s,dx,n),flat_(s,dy,n));return a;}
// One layer at this place.
Lay lay(int i,vec3 n){
 Lay t;vec4 k=uL[i*${ROWS}];int way=int(k.w);mat2 R=mat2(k.y,k.z,-k.z,k.y);float at=float(i);vec4 a=vec4(0),b=vec4(0),c=vec4(0);vec3 g=vec3(0);
 if(way==2){vec2 u=R*(vU.zw*uMap)*uReal.x*k.x,dx=R*Ux*k.x,dy=R*Uy*k.x;vec3 q=vec3(u,at);a=textureGrad(tMatA,q,dx,dy);b=textureGrad(tMatB,q,dx,dy);c=textureGrad(tMatC,q,dx,dy);
  // Which way the threads run on the model, from how its map lies there.
  vec3 px=dFdx(vP)*uReal.x,py=dFdy(vP)*uReal.x,r1_=cross(py,n),r2_=cross(n,px);float det=dot(px,r1_);vec2 s=b.xy*R;vec2 e=vec2(dot(s,Ux),dot(s,Uy));g=(e.x*r1_+e.y*r2_)*sign(det)/max(abs(det),1e-12);}
 else if(way==3){vec2 l=R*(flat_(1,vP*uReal.x,vec3(0,1,0))*k.x),dx=R*flat_(1,Px,vec3(0,1,0))*k.x,dy=R*flat_(1,Py,vec3(0,1,0))*k.x;vec3 q=vec3(l,at);a=textureGrad(tMatA,q,dx,dy);b=textureGrad(tMatB,q,dx,dy);c=textureGrad(tMatC,q,dx,dy);float up=smoothstep(.25,.75,abs(n.y));g=back_(1,b.xy*R,vec3(0,1,0))*up;b.z=mix(.5,b.z,up);}
 else{bool own=way==1;vec3 p=(own?vT:vP)*uReal.x,m=own?turnBy(vF,n):n,w=sides(m),dpx=own?Tx:Px,dpy=own?Ty:Py;vec4 B[3];float sum=0.;
  // Where two sides meet the higher one wins: stones stay whole.
  for(int s=0;s<3;s++)if(w[s]>0.){B[s]=textureGrad(tMatB,vec3(R*(flat_(s,p,m)*k.x+start(s,m)),at),R*flat_(s,dpx,m)*k.x,R*flat_(s,dpy,m)*k.x);float z=B[s].z+.15;w[s]*=z*z*z;sum+=w[s];}
  w/=max(sum,1e-6);
  for(int s=0;s<3;s++)if(w[s]>.004){vec3 q=vec3(R*(flat_(s,p,m)*k.x+start(s,m)),at);vec2 dx=R*flat_(s,dpx,m)*k.x,dy=R*flat_(s,dpy,m)*k.x;a+=w[s]*textureGrad(tMatA,q,dx,dy);b+=w[s]*B[s];c+=w[s]*textureGrad(tMatC,q,dx,dy);g+=w[s]*back_(s,B[s].xy*R,m);}
  if(own)g=turnBy(vec4(-vF.xyz,vF.w),g);}
 vec4 u=uL[i*${ROWS}+1],r=uL[i*${ROWS}+2];
 t.col=a.rgb*u.rgb;if(r.w>0.){vec4 v=noiseAt(n,2.6/k.x,1.);t.col*=1.+r.w*((v.r-.5)*vec3(.9,.95,1.05)+(v.b-.5)*.25);}t.ao=a.a;t.g=g*u.a;t.h=b.z;t.r=clamp(b.w*r.y+r.x,.02,1.);t.metal=c.r;t.alpha=c.g;t.glow=c.b*uL[i*${ROWS}+6].w;t.spec=c.a*2.;return t;}
// A thin clear film on something: light mirrored above and below it adds up or
// goes out, each colour at another thickness (Airy's sum).
vec3 film(vec3 f0,float c,float nm,float n){float s=sqrt(max(1.-(1.-c*c)/(n*n),0.)),a=(1.-n)/(1.+n),ra=mix(a,-1.,pow(1.-c,5.));vec3 rb=-sqrt(f0),ph=12.566371*n*nm*s/vec3(612.,549.,465.),co=cos(ph)*exp(-ph*ph*.0006);vec3 x=2.*ra*rb*co;return clamp((ra*ra+rb*rb+x)/(1.+ra*ra*rb*rb+x),0.,1.);}
#ifdef GLASS
${GLASSY}
#endif
float ggxA(vec3 H,vec3 N,vec3 X,float ax,float ay){float x=dot(H,X)/ax,y=dot(H,cross(N,X))/ay,z=dot(H,N),d=x*x+y*y+z*z;return 1./(PI*ax*ay*d*d);}
void main(){
 mat3 turn=mat3(uAnim);vec3 n0=normalize(gl_FrontFacing?vNo:-vNo);
 Px=dFdx(vP)*uReal.x;Py=dFdy(vP)*uReal.x;Tx=dFdx(vT)*uReal.x;Ty=dFdy(vT)*uReal.x;Ux=dFdx(vU.zw)*uMap*uReal.x;Uy=dFdy(vU.zw)*uMap*uReal.x;
 // What the shape tells of this place.
 float open_=clamp(vE.a,0.,1.),occ=1.,E=0.,C=clamp(1.-open_*1.15,0.,1.);
 if(uM[5].w>.5){vec4 q=texture(tGuide,vU.xy*uM[3].w);occ=mix(1.,q.r,uM[4].w);E=smoothstep(.04,.46,q.g);C=max(C*.6,q.b);}
 vec3 nw=normalize(turn*n0);float up=clamp(nw.y,0.,1.),foot=1.-smoothstep(0.,1.,(vW.y-uGround)/max(uBoxY.x,.05));
 // ---- the layers, one over the other
 Lay s=lay(0,n0);float cloud=noiseAt(n0,1.3/uL[0].x,1.).r;vec4 p2=uL[2],p6=uL[6],p7=uL[7],p8=uL[8],p9=uL[9];
 vec3 dif=s.col*(1.-s.metal),spc=mix(vec3(clamp(p2.z*s.spec,0.,.25)),s.col,s.metal),col=s.col,g=s.g,sheen=p7.rgb,f82=p8.rgb,sc=p9.rgb;float h=s.h,r=s.r,metal=s.metal,ao=s.ao,glow=s.glow,f0=p2.z*s.spec,coat=p6.y*s.spec,cr=p6.z,aniso=p8.w,nm=filmOf(p9.w,mix(s.h,cloud,.65)),fn=filmN(p9.w),alpha=uBody[0].x>.5?s.alpha:1.,border=0.,tr=0.;
#ifdef GLASS
 tr=uGlass[0].x;
#endif

 for(int i=1;i<uN;i++){int b=i*${ROWS};vec4 m=uL[b+3],q=uL[b+4],e=uL[b+5];if(m.x<=-9.)continue;
  float k=m.x+m.y*E+m.z*C+m.w*up*up+q.x*clamp(-nw.y,0.,1.)+q.y*foot;if(k<=0.)continue;k=min(k,1.);Lay t;bool have=false;
  if(e.w!=0.||e.z!=0.||q.z>0.){float n=.5;if(q.z>0.){vec4 a=noiseAt(n0,q.w,1.);n=a.r*.62+a.b*.38;if(e.y>0.)n=mix(n,noiseAt(n0,q.w,.07).g,e.y*(1.-up));}
   if(e.w!=0.){t=lay(i,n0);have=true;}
   float w=clamp(q.z+abs(e.z)+abs(e.w),0.,1.),v=(q.z*n+(e.z>0.?e.z*(1.-h):-e.z*h)+e.w*(have?t.h:.5))/max(q.z+abs(e.z)+abs(e.w),1e-4),soft=max(e.x,.01);
   k=mix(k,clamp((k*(1.+soft)-(1.-v))/soft,0.,1.),w);}
  if(k<=.002)continue;if(!have)t=lay(i,n0);k*=t.alpha;if(k<=.002)continue;tr*=1.-k;
  vec4 a=uL[b+2],c=uL[b+6],d=uL[b+7],f=uL[b+8],z=uL[b+9];
  // A coat of paint or dust follows the relief under it; thick stuff fills it.
  float over=clamp(c.x*1.2/max(p6.x,1e-6),0.,1.);
  dif=mix(dif,t.col*(1.-t.metal),k);spc=mix(spc,mix(vec3(clamp(a.z*t.spec,0.,.25)),t.col,t.metal),k);
  col=mix(col,t.col,k);g=mix(g,g*(1.-over)+t.g,k);h=mix(h,max(h,t.h),k*over);r=mix(r,t.r,k);metal=mix(metal,t.metal,k);ao=mix(ao,mix(ao*t.ao,t.ao,over),k);glow=mix(glow,t.glow,k);f0=mix(f0,a.z*t.spec,k);coat=mix(coat,c.y*t.spec,k);cr=mix(cr,c.z,k);sheen=mix(sheen,d.rgb,k);f82=mix(f82,f.rgb,k);aniso=mix(aniso,f.w,k);sc=mix(sc,z.rgb,k);nm=mix(nm,filmOf(z.w,mix(t.h,cloud,.65)),k);fn=mix(fn,filmN(z.w),k);border+=d.w*k;}
 if(alpha<.5)discard;
 // The step at the border of a layer that lies on another one.
 {vec3 r1_=cross(Py,n0),r2_=cross(n0,Px);float det=dot(Px,r1_);vec3 q=(dFdx(border)*r1_+dFdy(border)*r2_)*sign(det)/max(abs(det),1e-12);float l=length(q);g+=l>1.5?q*1.5/l:q;}
 g-=n0*dot(g,n0);float st=length(g);if(st>3.)g*=3./st;vec3 n=normalize(n0-g),nc=normalize(n0-g*fract(uL[0].w)*1.1111);
 if(uMode==1){dif=col=vec3(.40);spc=vec3(.04);metal=0.;f0=.04;r=.52;coat=0.;sheen=sc=vec3(0);glow=nm=aniso=tr=0.;}
 vec3 V=normalize(uEye-vW),N=normalize(turn*n),Nc=normalize(turn*nc),Ng=normalize(turn*n0);
 if(uMode>=4){float lit=.55+.45*max(dot(Ng,normalize(vec3(.35,.8,.45))),0.);vec3 c=uMode==4?pow(N*.5+.5,vec3(2.2)):uMode==6?vec3(pow(min(open_,ao*occ),1.4)):uMode==7?vec3(E):uMode==8?vec3(C):col*lit;
  if(uMode==10){vec3 R=reflect(-V,Ng);float z=atan(R.y,length(R.xz))*13.,w=max(fwidth(z),1e-3);c=mix(vec3(.02),vec3(.92),smoothstep(-w,w,sin(z)*.32));}o=vec4(c,1.);return;}
 // Many small slopes in one point of the picture make it duller, not sparkling.
 {vec3 a=dFdx(N),b=dFdy(N);float v=.25*(dot(a,a)+dot(b,b));float q=r*r;r=sqrt(sqrt(min(q*q+min(2.*v,.18),1.)));}
 r=clamp(r,.03,1.);cr=clamp(cr,.015,1.);
 // ---- light
 float nv=clamp(abs(dot(N,V)),1e-3,1.),ncv=clamp(abs(dot(Nc,V)),1e-3,1.),oc=min(min(open_*1.06,1.),occ*ao);bool in_=uIn>.5;
 vec3 F0=spc,diff=dif;
 vec3 e0=vE.rgb;if(in_)e0=sqrt(e0*e0+uFill[0]*uFill[0]);vec3 Eo=e0*min(1.,occ*ao/max(open_,.05)),M=turn*vM;
 float a0=max(dot(vM,n0),1e-5);
 // Under the skin light goes on, red farthest: it comes round into the shadow.
 vec3 ns=normalize(mix(n,n0,.7));float b1=max(dot(vM,n),0.),b2=max(dot(vM,ns),0.);vec3 lean=clamp((mix(vec3(b1),vec3(b2),min(sc*1.4,1.))+.05*a0)/(a0*1.05),.2,2.4);vec3 L=uSun;float nl=dot(N,L),ng=dot(Ng,L),seen=0.;
 if(uSunS[0].w>0.&&(ng>-.35||nl>0.))seen=sunSeen(vW,Ng);float hard=seen*smoothstep(-.02,.06,ng)*(in_?uPane.g:1.);
 vec3 wrap=sc*.55,sunD=clamp((vec3(nl)+wrap)/((1.+wrap)*(1.+wrap)),0.,1.);float softSeen=mix(hard,max(hard,seen),.0);
 vec3 lit=diff*(Eo*lean*(1.+sc*.18)+uSunC*(mix(vec3(max(nl,0.)*hard),sunD*mix(hard,1.,.25*float(ng>-.35)*step(.001,dot(sc,vec3(1))))*max(hard,.35*step(.001,dot(sc,vec3(1)))),min(sc*3.,1.))))/PI;
 vec3 R=reflect(-V,N);vec2 ab=dfg(nv,r);vec3 F=F0;if(nm>1.)F=film(F0,nv,nm,max(fn,1.05));
 // Metals lose their colour towards the rim, each its own way: the measured dip near 82 degrees.
 vec3 fr=F*ab.x+ab.y;if(metal>.01&&dot(f82,vec3(1))<2.999){float x=pow(1.-nv,5.);vec3 dip=(F+(1.-F)*.462)*(1.-f82);fr-=dip*(nv*pow(1.-nv,6.)/.0566)*metal*.9;fr=max(fr,0.);}
 float so=in_?1.:openTo(nv,oc,r),so2=in_?1.:openTo(ncv,oc,cr);vec3 lobe=vec3(0),X=vec3(1,0,0);
 #define ROOM(q,rr) (in_?mix(uInner.rgb,Eo/PI,.7):around(vW,q,rr))
 if(aniso>.05&&uCheap<.5){vec4 k=uL[0];int way=int(k.w);vec3 l=vec3(k.y,-k.z,0);if(way==2){vec3 px=dFdx(vP),py=dFdy(vP);float d=Ux.x*Uy.y-Ux.y*Uy.x;l=normalize(px*Uy.y-py*Ux.y)*sign(d);X=normalize(turn*l);}
  else{vec3 m=way==1?turnBy(vF,n0):n0,w=sides(m);l=w.x*back_(0,l.xy,m)+w.y*back_(1,l.xy,m)+w.z*back_(2,l.xy,m)+vec3(1e-5,0,0);if(way==1)l=turnBy(vec4(-vF.xyz,vF.w),l);X=normalize(turn*l);}
  vec3 ac=normalize(cross(N,X)+1e-5);float j=fract(ign(gl_FragCoord.xy)+uSeed*.61803399),wide=mix(r,min(r*2.1,.55),aniso)*.62;for(int i=0;i<6;i++){float u=((float(i)+j)/6.*2.-1.)*.97,e=wide*u/sqrt(1.-u*u);vec3 q=reflect(-V,normalize(N+ac*e));q=dot(q,N)<.02?normalize(q+N*(.02-dot(q,N))):q;lobe+=ROOM(q,r*mix(1.,.62,aniso));}lobe/=6.;}
 else lobe=ROOM(normalize(mix(R,N,r*r*.5)),r);

#ifdef GLASS
 lit*=1.-tr;if(tr>.003&&uMode==0)lit+=tr*(1.-clamp(max(fr.r,max(fr.g,fr.b)),0.,1.))*through(vP,N*turn,n0,V*turn,r,s.col,turn);
#endif
 vec3 out_=lit+lobe*fr*so*(1.+F*(1./max(ab.x+ab.y,.2)-1.)*.6);vec3 H=normalize(L+V);float nh=max(dot(N,H),0.),vh=max(dot(V,H),0.);
 if(hard>0.&&nl>0.){float a=r*r;a*=a;float d;if(aniso>.05){float q=r*r;d=ggxA(H,N,normalize(cross(cross(N,X),N)),max(q*mix(1.,.30,aniso),.003),max(q*mix(1.,2.2,aniso),.003));}else d=ggx(nh,max(a,2e-4));out_+=uSunC*hard*nl*(F+(1.-F)*pow(1.-vh,5.))*d*smith(nv,nl,a);}
 // The fine hairs of cloth and dust catch light from the side.
 if(dot(sheen,vec3(1))>.003){float k=pow(1.-nv,3.)*.85+.035;vec3 e=(Eo*lean+uSunC*hard*(max(nl,0.)*.6+.12))/PI;vec3 q=sheen*k;out_=out_*(1.-max(q.r,max(q.g,q.b))*.6)+q*e*1.6;}
 out_+=col*glow;
 if(coat>.01){float cf=(.04+.96*pow(1.-ncv,5.))*coat;out_*=(1.-cf)*(1.-.09*coat);vec3 Rc=reflect(-V,Nc);vec2 cb=dfg(ncv,cr);out_+=ROOM(Rc,cr)*so2*(.04*cb.x+cb.y)*coat;
  float cl=dot(Nc,L);if(hard>0.&&cl>0.){float a=max(cr*cr,.0022);a*=a;float x=max(dot(Nc,H),0.);out_+=min(uSunC*hard*cl*(.04+.96*pow(1.-vh,5.))*ggx(x,max(a,1e-5))*smith(ncv,cl,a)*coat,vec3(60.));}}
 o=vec4(max(out_,0.),glow>0.?max(col.r,max(col.g,col.b))*glow:0.);}`;

  S.lookMirrorF = S.lookF.replace('o=vec4(max(out_,0.),glow>0.?max(col.r,max(col.g,col.b))*glow:0.);}', 'if(vW.y<uGround)discard;o=vec4(max(out_,0.),.25+.75*clamp((vW.y-uGround)/uBig,0.,1.));}');

  // The noise the masks are made of: clouds, streaks, fine grain, blots.
  const NOISEF = (tools) => `out vec4 o;uniform vec2 uPx;
${tools}
void main(){vec2 u=gl_FragCoord.xy*uPx;float a=fb(bend(u,ivec2(3),3,.6,3),ivec2(3),6,.62,5);float b=sat(.5+.55*fbm(u+vec2(0,.01*gn(u,ivec2(5),7)),ivec2(14,3),6,.66,9)+.25*fbm(u,ivec2(60,5),3,.6,11));float c=fb(u,ivec2(30),4,.74,13);float d=sat(max(spots(bend(u,ivec2(20),2,.4,15),ivec2(11),.5,.15,17),spots(u+.3,ivec2(29),.5,.2,19)));
 // Every value comes as often as any other: half a slider covers half the place.
 a=smoothstep(.0,1.,sat((a-.5)*1.35+.5));b=sat((b-.5)*1.25+.5);c=sat((c-.5)*1.3+.5);o=vec4(a,b,c,d);}`;

  const num = (v, d) => (v === undefined || v === null || v === '' ? d : Number(v)), three = (v, d) => (v === undefined || v === null ? d : typeof v === 'number' ? [v, v, v] : BV.lightOf(v));
  const F0 = (ior) => ((ior - 1) / (ior + 1)) ** 2;

  // One material: its layers as they are told in its file.
  class Look {
    constructor(g, spec) { Object.assign(this, { g, spec, dirty: true, u: new Float32Array(ROWS * MOST * 4) }); Look.painter = Look.painter && Look.painter.g === g ? Look.painter : new BV.Painter(g); this.told(); }
    static lib() { return window.MATERIALS || { surfaces: {}, materials: [] }; }
    static named(id) { return Look.lib().materials.find((m) => m.id === id); }
    layers() { return (this.spec.layers || []).filter((l) => !l.off && Look.lib().surfaces[l.surface]).slice(0, MOST); }
    // Changed by a slider, a layer more or less.
    change(spec) { this.spec = spec; this.dirty = true; this.told(); }
    warm() { for (const l of this.layers()) Look.painter.warm(l.surface); this.g.warm(S.lookV, S.lookF, this.defs()); }
    ready() { return this.layers().every((l) => Look.painter.ready(l.surface)) && this.g.ready(S.lookV, S.lookF, this.defs()); }
    defs() { return this.glass ? { GLASS: 1 } : {}; }
    // Paints what changed. While a slider moves the tiles are smaller.
    refresh(quick) {
      const list = this.layers(), n = list.length, size = quick ? 512 : n > (this.foreign ? 1 : 5) ? 1024 : 2048; if (!n) return false; if (!this.dirty && this.tiles && (quick || this.tiles.size >= size)) return false;
      if (!this.tiles || this.tiles.n !== n || (this.tiles.size !== size)) { if (this.tiles) this.tiles.free(); this.tiles = new BV.Tiles(this.g, n, size); }
      let some = false; list.forEach((l, i) => { some = Look.painter.paint(this.tiles, i, l) || some; }); if (some) this.tiles.mips(); this.dirty = false; return some;
    }
    static noise(g) {
      if (!Look.grain || Look.grain.g !== g) { const N = 1024, t = g.texture({ w: N, h: N, format: 'RGBA8', mips: true, wrap: true }), f = g.target([t]), gl = g.gl, was = gl.getParameter(gl.FRAMEBUFFER_BINDING); for (const k of [gl.BLEND, gl.DEPTH_TEST, gl.CULL_FACE, gl.SCISSOR_TEST]) gl.disable(k); g.into(f, N, N); g.use(g.program(S.fill, NOISEF(Look.lib().tools)), { uPx: [1 / N, 1 / N] }); g.fill(); g.mips(t); gl.deleteFramebuffer(f); gl.bindFramebuffer(gl.FRAMEBUFFER, was); Look.grain = { g, t }; }
      return Look.grain.t;
    }
    told() {
      const u = this.u; u.fill(0); const list = this.layers(), lib = Look.lib();
      list.forEach((l, i) => {
        const s = lib.surfaces[l.surface], b = i * ROWS * 4, k = { ...s.look, ...l.look }, m = l.mask || {}, d = l.blend || {}, size = num(l.size, s.size), deep = num(l.deep, s.deep) * (size / s.size), t = num(l.turn, 0) * Math.PI / 180, tint = three(l.tint, [1, 1, 1]), lie = l.lay || (this.own && (s.lay === 'up' || s.lay === 'grain' || s.lay === 'own') ? 'own' : s.lay) || 'any', way = { any: 0, grain: 1, own: 2, up: 0, top: 3 }[this.foreign && lie === 'own' ? 'up' : lie] ?? 0;
        u.set([1 / size, Math.cos(t), Math.sin(t), way + 0.9 * Math.min(1, Math.max(0, num(k.coat_bump, 0.35)))], b); u.set([...tint, num(l.bump, 1)], b + 4); const rough = l.rough === undefined ? [0, 1] : Array.isArray(l.rough) ? l.rough : [Number(l.rough), 1]; u.set([rough[0], rough[1], k.f0 !== undefined ? num(k.f0) : F0(num(k.ior, 1.5)), num(l.vary, 0)], b + 8);
        u.set([i === 0 ? 1 : num(m.amount, 1), num(m.edges, 0), num(m.hollows, 0), num(m.up, 0)], b + 12); u.set([num(m.under, 0), num(m.foot, 0), i === 0 ? 0 : num(m.noise, 0), num(m.noise_size, 0.6)], b + 16);
        u.set([num(m.contrast, 0.35), num(m.streaks, 0), num(d.fill, 0), num(d.own, 0)], b + 20); u.set([deep * num(l.bump, 1), num(k.coat, 0), num(k.coat_rough, 0.04), num(k.glow, 0) * 6], b + 24);
        const sheen = three(k.sheen_color, [1, 1, 1]).map((x) => x * num(k.sheen, 0)), sc = three(k.scatter_color, [1, 0.6, 0.4]).map((x) => x * num(k.scatter, 0)); u.set([...sheen, num(d.lift, 0) / 1000], b + 28); u.set([...three(k.f82, [1, 1, 1]), num(k.aniso, 0)], b + 32); u.set([...sc, Math.min(4095, Math.round(num(k.film, 0))) + 4096 * Math.round((Math.min(2.6, Math.max(1, num(k.film_ior, 1.4))) - 1) * 20) + 0.9 * Math.min(1, Math.max(0, num(k.film_vary, 0)))], b + 36);
      });
      const look = list[0] ? { ...lib.surfaces[list[0].surface].look, ...list[0].look } : {}, white = [0.85, 0.87, 0.9];
      this.glass = num(look.glass, 0) > 0 ? new Float32Array([num(look.glass), num(look.glass_depth, 0.05), num(look.disperse, 0), num(look.ior, 1.5), ...three(look.cloud_color, white), num(look.cloudy, 0), num(look.veil, 0), num(look.veil_size, 0.2), num(look.bounces, 6), num(look.thin, 0), ...three(look.veil_color, white), num(look.veil_dense, 60)]) : null;
      this.n = list.length; const first = list[0] && lib.surfaces[list[0].surface]; this.size = first ? num(list[0].size, first.size) : 1; this.cut = first && first.cut ? 1 : 0; this.rise = num((this.spec.show || {}).rise, 0);
    }
    // How many real metres one metre of the shape stands for.
    values(real = 1, box = 1, fine = false) { const N = this.tiles ? this.tiles.size : 1024, tile = this.size / N; return { uL: this.u, uN: this.n, uReal: [real, fine ? this.rise : 0, Math.max(0, Math.log2((real * 0.0022) / tile)), 900], uBody: new Float32Array([this.cut, 0, 0, 0, ...Array(12).fill(0)]), uBoxY: [box * 0.45, 0, 0], uMap: this.map || [1, 1], ...(this.glass ? { uGlass: this.glass } : {}) }; }
    bind() { const g = this.g; g.bind('tMatA', this.tiles.t[0], 2); g.bind('tMatB', this.tiles.t[1], 2); g.bind('tMatC', this.tiles.t[2], 2); g.bind('tMatN', Look.noise(g)); }
    // Its colour, metal and roughness from far off, for the light it throws on what stands round it.
    mean() {
      if (!this.tiles) return null; const g = this.g, gl = g.gl, was = gl.getParameter(gl.FRAMEBUFFER_BINDING), f = gl.createFramebuffer(), top = Math.floor(Math.log2(this.tiles.size)), u = this.u, out = { col: [0, 0, 0], metal: 0, rough: 0.5 }; gl.bindFramebuffer(gl.FRAMEBUFFER, f);
      const px = (t, i, float) => { gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, t, top, i); const a = float ? new Float32Array(4) : new Uint8Array(4); gl.readPixels(0, 0, 1, 1, gl.RGBA, float ? gl.FLOAT : gl.UNSIGNED_BYTE, a); return [...a].map((x) => (float ? x : x / 255)); };
      // Each layer over the last, as much of it as an even shape would have.
      for (let i = 0; i < this.tiles.n; i++) {
        const a = px(this.tiles.t[0], i), b = px(this.tiles.t[1], i, true), c = px(this.tiles.t[2], i), q = i * ROWS * 4, k = i ? Math.min(1, Math.max(0, u[q + 12] + u[q + 13] * 0.1 + u[q + 14] * 0.15 + u[q + 15] * 0.17 + u[q + 16] * 0.17 + u[q + 17] * 0.25)) * c[1] : 1, to = (x, y) => x + (y - x) * k;
        out.col = out.col.map((x, j) => to(x, a[j] ** 2.2 * u[q + 4 + j])); out.metal = to(out.metal, c[0]); out.rough = to(out.rough, Math.min(1, Math.max(0.03, b[3] * u[q + 9] + u[q + 8])));
      }
      gl.bindFramebuffer(gl.FRAMEBUFFER, was); gl.deleteFramebuffer(f); return out;
    }
    free() { if (this.tiles) this.tiles.free(); this.tiles = null; }
  }

  // Every part of a model that hangs together gets a frame of its own: grain
  // runs along its longest side, and starts elsewhere on every part.
  const FRAMES = {
    of(glb) {
      const P = glb.pos, I = glb.idx, n = P.length / 3, up = new Int32Array(n), seat = new Map(); for (let i = 0; i < n; i++) up[i] = i; const top = (i) => { while (up[i] !== i) { up[i] = up[up[i]]; i = up[i]; } return i; };
      for (let i = 0; i < n; i++) { const k = `${Math.round(P[i * 3] * 5e3)},${Math.round(P[i * 3 + 1] * 5e3)},${Math.round(P[i * 3 + 2] * 5e3)}`, o = seat.get(k); if (o === undefined) seat.set(k, i); else up[top(i)] = top(o); }
      for (let i = 0; i < I.length; i += 3) { const a = top(I[i]), b = top(I[i + 1]), c = top(I[i + 2]); up[b] = a; up[c] = a; }
      const parts = new Map(); for (let i = 0; i < n; i++) { const r = top(i); let q = parts.get(r); if (!q) parts.set(r, (q = { n: 0, m: [0, 0, 0], c: [0, 0, 0, 0, 0, 0] })); q.n++; for (let k = 0; k < 3; k++) q.m[k] += P[i * 3 + k]; }
      for (const q of parts.values()) for (let k = 0; k < 3; k++) q.m[k] /= q.n;
      for (let i = 0; i < n; i++) { const q = parts.get(top(i)), x = P[i * 3] - q.m[0], y = P[i * 3 + 1] - q.m[1], z = P[i * 3 + 2] - q.m[2]; q.c[0] += x * x; q.c[1] += y * y; q.c[2] += z * z; q.c[3] += x * y; q.c[4] += x * z; q.c[5] += y * z; }
      let nth = 0; const T = new Float32Array(n * 3), F = new Int16Array(n * 4);
      for (const q of parts.values()) {
        const [a, b, c, d, e, f] = q.c, A = [[a, d, e], [d, b, f], [e, f, c]]; let x = a >= b && a >= c ? [1, 0, 0] : b >= c ? [0, 1, 0] : [0, 0, 1]; for (let k = 0; k < 24; k++) { const y = A.map((r) => r[0] * x[0] + r[1] * x[1] + r[2] * x[2]), l = Math.hypot(...y) || 1; x = y.map((v) => v / l); }
        const big = Math.max(a, b, c), mid = a + b + c - big - Math.min(a, b, c); const near = x.findIndex((v) => Math.abs(v) > 0.975); if (near >= 0 || mid > big * 0.72) { const k = mid > big * 0.72 ? 0 : near; x = [0, 1, 2].map((i) => (i === k ? 1 : 0)); }
        // Up stays up as far as it can.
        const u = Math.abs(x[1]) > 0.9 ? [1, 0, 0] : [0, 1, 0]; const cross = (p, r) => [p[1] * r[2] - p[2] * r[1], p[2] * r[0] - p[0] * r[2], p[0] * r[1] - p[1] * r[0]], unit = (p) => { const l = Math.hypot(...p) || 1; return p.map((v) => v / l); }; const z = unit(cross(x, u)), y = cross(z, x);
        // From the model into the part: x, y, z are the rows.
        const m = [x, y, z], tr = m[0][0] + m[1][1] + m[2][2]; let w; if (tr > 0) { const s = Math.sqrt(tr + 1) * 2; w = [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, s / 4]; } else if (m[0][0] > m[1][1] && m[0][0] > m[2][2]) { const s = Math.sqrt(1 + m[0][0] - m[1][1] - m[2][2]) * 2; w = [s / 4, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s, (m[2][1] - m[1][2]) / s]; } else if (m[1][1] > m[2][2]) { const s = Math.sqrt(1 + m[1][1] - m[0][0] - m[2][2]) * 2; w = [(m[0][1] + m[1][0]) / s, s / 4, (m[1][2] + m[2][1]) / s, (m[0][2] - m[2][0]) / s]; } else { const s = Math.sqrt(1 + m[2][2] - m[0][0] - m[1][1]) * 2; w = [(m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, s / 4, (m[1][0] - m[0][1]) / s]; }
        q.f = w; q.x = m; nth++; q.o = parts.size > 1 ? [nth * 0.7548777 % 1 * 7, nth * 0.5698403 % 1 * 7, nth * 0.3819660 % 1 * 7] : [0, 0, 0];
      }
      for (let i = 0; i < n; i++) { const q = parts.get(top(i)), d = [P[i * 3] - q.m[0], P[i * 3 + 1] - q.m[1], P[i * 3 + 2] - q.m[2]]; for (let k = 0; k < 3; k++) T[i * 3 + k] = q.x[k][0] * d[0] + q.x[k][1] * d[1] + q.x[k][2] * d[2] + q.o[k]; for (let k = 0; k < 4; k++) F[i * 4 + k] = Math.round(q.f[k] * 32767); }
      return { T, F, parts: parts.size };
    },
    // Puts them into a loaded model, once.
    into(car) {
      if (car.framed) return; const g = car.g, gl = g.gl, { T, F } = FRAMES.of(car.glb); gl.bindVertexArray(car.all); const add = (at, data, n, type, unit) => { const b = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, b); gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW); gl.enableVertexAttribArray(at); gl.vertexAttribPointer(at, n, type, unit, 0, 0); car.buffers.push(b); };
      add(3, T, 3, gl.FLOAT, false); add(4, F, 4, gl.SHORT, true); gl.bindVertexArray(null); car.framed = true;
    }
  };
  Object.assign(BV, { Look, FRAMES });
})();
