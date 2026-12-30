//! name: Leather
//! kind: leather
//! about: Grain of small pebbles, pores, wrinkles where it bends, rubbed high places; pierced or quilted if wanted.
//! size: 0.2
//! deep: 0.0005
//! lay: own
//! needs cloth_tools
//! set grain 130 20..260 Pebbles across a tile
//! set relief 0.6 0..1 How deep the grain is
//! set even 0.25 0..1 Grown, or pressed in evenly
//! set wrinkles 0.4 0..1 Long wrinkles
//! set old 0.0 0..1 Dried out and cracked
//! set scuffs 0.2 0..1 Scratches
//! set worn 0.3 0..1 Rubbed on the high places
//! set tones 0.5 0..1 Clouds in its colour
//! set shine 0.45 0..1 Matt to polished
//! set holes 0 0..70 Rows of holes in a tile (0 none)
//! set quilt 0 0..8 Quilted: diamonds in a tile (0 none)
//! color main #4f3222 The leather
//! color deep #23130c In the grain
//! color worn #8a6142 Rubbed
//! color thread #6b4a33 Thread of the seams
void surface(vec2 u,inout Surf s){
 int n=int(grain);float slow=fbm(u,ivec2(3),5+Z0,.58,3);float mid=fbm(u,ivec2(17),3+Z0,.65,5);float mic=fbm(u,ivec2(260),2+Z0,.8,7);
 vec2 q=mix(bend(u,ivec2(max(n/6,2)),3+Z0,.75,9),u,even*.8);Cel a=cell_(q,ivec2(n,n*4/5),mix(1.,.75,even),11);vec4 r=r4(a.id,13);
 // Some borders of the pebbles are deep, some hardly there.
 float some=mix(smoothstep(-.45,.35,gn(u,ivec2(n/3),15)),1.,even*.8);float groove=(1.-smoothstep(.02,mix(.20,.30,even),a.edge))*mix(.35,1.,some);float dome=sat(1.-sq(a.f1*1.1));float sub=pow(1.-min(abs(gn(q,ivec2(n*2,n*3/2),17))*3.4,1.),2.)*(1.-even);
 float wr_=0.;if(wrinkles>.01){vec2 b=bend(u,ivec2(5),3+Z0,.8,19);float w1=1.-min(abs(gn(b,ivec2(5,17),21))*5.5,1.);float w2=1.-min(abs(gn(b+.37,ivec2(12,41),23))*4.,1.);wr_=wrinkles*(w1*w1*.85*smoothstep(-.35,.35,slow)+w2*w2*.55*smoothstep(-.3,.4,-slow+mid*.4));}
 float cr=0.;float raw=0.;if(old>.01){Cel k=cell_(bend(u,ivec2(18),4+Z0,.8,25),ivec2(15,21),1.,27);float w=.03+.09*sat(.5+slow);float part=smoothstep(.55-.9*old,.95-.7*old,fb(u,ivec2(4),3+Z0,.55,29)+.25*mid);cr=(1.-smoothstep(w*.3,w,k.edge))*part;raw=(1.-smoothstep(w,w*2.6,k.edge))*part*(.5+.5*mic);}
 float pore=smoothstep(.4,.9,spots(u,ivec2(n*2/3),.30,.35,31))*(1.-even);float sc=scuffs>.01?scuffs*max(hairs(u,ivec2(9),1.,.007,.3,33),hairs(u+.4,ivec2(23),.9,.012,.3,35)*.7):0.;
 float h=.62+relief*(.16*dome-.40*groove-.10*sub+.06*(r.x-.5))-.42*wr_-.55*cr-.12*pore*relief-.05*sc+.012*mic;
 float dark=sat(relief*.85*groove+.30*sub*relief+.75*wr_+cr+.5*pore*relief);float high=smoothstep(.52,.80,h+.08*slow);
 vec3 c=mix(c_main,c_deep,dark*.80);c*=1.+tones*(.22*slow+.08*mid)+.05*mic+.07*(r.y-.5);c=mix(c,c_worn,sat(worn*(high*smoothstep(-.25,.65,slow+.35*mid)+.25*smoothstep(.2,.9,slow)))*.75+.35*sc);c=mix(c,mix(c_worn,vec3(lum(c_worn))*1.3,.35),raw*.55*old);
 float ro=mix(.78,.30,shine)+.10*dark-.06*high*worn+.05*slow*tones+.03*mic+.14*max(sc,raw*old);float hh=h;
 if(quilt>.5){vec3 k=quilt_(u,int(quilt+.5),uSize,.0044,.00042);hh=.10+.74*k.x+.055*h-.05*k.z;c*=mix(1.,.72,k.z*.8);if(k.y>0.){hh=max(hh,.115+.05*k.y);c=c_thread*(.7+.4*k.y);ro=.62;}}
 if(holes>.5){int m=int(holes+.5);vec2 p=u*vec2(float(m),float(m)*1.0);p.x+=.5*mod(floor(p.y),2.);vec2 f=fract(p)-.5;float d=length(f)+.01*mid;float o=1.-smoothstep(.155,.195,d);hh=mix(hh,0.,o);c=mix(c,c_deep*.25,smoothstep(.215,.165,d));ro=mix(ro,.95,o);}
 s.col=c;s.h=sat(hh);s.rough=ro;s.ao=1.-.35*dark;
}
