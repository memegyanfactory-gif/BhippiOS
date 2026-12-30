//! name: Hull plates
//! kind: effects
//! about: Plates of a spaceship: big and small ones, seams, bolts, hatches, marks, and light in the seams if you want.
//! size: 1.6
//! deep: 0.010
//! set count 0.4 0..1 How many plates
//! set tones 0.5 0..1 How different they are
//! set bolts 0.5 0..1 Bolts
//! set lights 0.0 0..1 Light in the seams
//! set worn 0.4 0..1 Bare metal at the rims
//! color main #a9adb0 The plates
//! color second #5b6166 Darker plates
//! color light #38d0ff The light
//! lay: up
//! look glow=1.8
void surface(vec2 u,inout Surf s){
 int n=int(mix(2.,6.,count)+.5);vec2 p=u*float(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);vec2 lo=vec2(0);vec2 hi=vec2(1);vec2 key=vec2(c);
 // Every plate is cut again, two or three times, across its longer side.
 for(int k=0;k<4;k++){vec4 r=r4(wr(ivec2(key*37.+.5),ivec2(1<<20)),3+k*3);if(k>1&&r.x<.45)break;vec2 z=hi-lo;bool across=z.x*(.75+.5*r.y)>z.y;float m=.3+.4*floor(r.z*3.)/2.;if(across){float x=lo.x+z.x*m;if(f.x<x){hi.x=x;key+=vec2(.13,.07);}else{lo.x=x;key+=vec2(.29,.19);}}else{float y=lo.y+z.y*m;if(f.y<y){hi.y=y;key+=vec2(.05,.31);}else{lo.y=y;key+=vec2(.17,.23);}}}
 vec2 size=(hi-lo)*uSize/float(n);vec2 in_=(f-lo)/(hi-lo)*2.-1.;vec4 r=r4(ivec2(floor(key*1000.)),23);float rim=rimOf(in_,size,.0025,.012);float plate_=smoothstep(.0,.0035,rim);float seam=1.-plate_;
 float tone=(r.x-.5)*tones;vec3 col=mix(c_main,c_second,step(1.-.24*tones,r.y))*(1.+.22*tone);float h=.62+.20*tone*plate_-.55*seam;float slow=fb(u,ivec2(3),5,.6,25);float fine=fbm(u,ivec2(120,30),3,.7,27);float rough_=.42+.12*(slow-.5)+.05*fine;float metal_a=0.;
 // Rows of bolts, vents, a hatch.
 vec2 e=(1.-abs(in_))*size*.5;float bolt=0.;if(r.z<bolts){vec2 m=(in_*.5+.5)*size;vec2 g=vec2(.085);vec2 a=abs(fract(m/g-.0)-.5)*g;float edge=min(abs(e.x-.028),abs(e.y-.028));vec2 v=e.x<e.y?vec2(e.x-.028,a.y):vec2(a.x,e.y-.028);bolt=(1.-smoothstep(.0055,.0075,length(v)))*step(.020,min(e.x,e.y));h+=.14*bolt;}
 if(r.w>.72&&min(size.x,size.y)>.16){vec2 m=in_*size*.5;float vent=step(abs(m.x),size.x*.28)*step(abs(m.y),size.y*.28);float y=fract(m.y/.026);h-=vent*.45*smoothstep(.0,.5,y)*(1.-smoothstep(.80,.98,y));col=mix(col,col*.45,vent*smoothstep(.2,.7,y));}
 else if(r.w>.52&&min(size.x,size.y)>.14){float q=rimOf(in_,size,.035,.03);float g=1.-smoothstep(.001,.0035,abs(q-.004));h-=.35*g;col*=1.-.35*g;}
 float wear_=worn*smoothstep(.60,.85,fb(u,ivec2(34),4,.75,29)*.55+.62*(1.-smoothstep(.0,.010,rim)))*plate_;wear_=max(wear_,bolt*.6*worn);col=mix(col,vec3(.56,.57,.58),wear_);metal_a=wear_;rough_=mix(rough_,.35,wear_);
 float on=lights*seam*step(.35,r1(c,31));vec3 a=mix(col*(1.-.55*seam),c_light*1.4,on);s.col=a*(1.-.08*smoothstep(.45,.9,slow));s.glow=on;s.h=sat(h);s.rough=rough_;s.metal=metal_a;s.ao=mix(.6,1.,plate_);
}
