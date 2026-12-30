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
 // Pebbles, a little longer than wide, with smaller ones cut into them by fine lines.
 vec2 q=u+(1.-even*.8)*(.020*vec2(gn(u,ivec2(3),8),gn(u,ivec2(4),9))+.26*vec2(gn(u,ivec2(n/3),10),gn(u,ivec2(n/3),12))/float(n));Cel a=cell_(q,ivec2(n,n*4/5),mix(1.,.72,even),11);vec4 r=r4(a.id,13);
 float some=mix(smoothstep(-.45,.35,gn(u,ivec2(n/3),15)),1.,even*.8);float groove=(1.-smoothstep(.02,mix(.19,.30,even),a.edge))*mix(.35,1.,some);float dome=sat(1.-sq(a.f1*1.1));
 Cel m=cell_(q+.37,ivec2(n*2,n*7/4),1.,17);float sub=(1.-smoothstep(.02,.15,m.edge))*(1.-even)*(.45+.55*some);
 // Long wrinkles are the borders of long cells; in old leather they open.
 float wr_=0.;float cr=0.;float raw=0.;if(wrinkles>.01||old>.01){vec2 b=u+vec2(.010,.014)*vec2(fbm(u,ivec2(17),4+Z0,.62,19),fbm(u,ivec2(17),4+Z0,.62,20));Cel k=cell_(b,old>.3?ivec2(23,37):ivec2(8,23),1.,25);
  float part=smoothstep(-.55,.45,slow+.9*(r1(k.id,27)-.5)+.5*gn(u,ivec2(7),28));wr_=wrinkles*(1.-smoothstep(.0,.05+.07*part,k.edge))*part*(1.-.8*old);
  if(old>.01){float w=.022+.075*sat(.35+slow+.7*mid);float open=smoothstep(.55-.9*old,.95-.7*old,fb(u,ivec2(4),3+Z0,.55,29)+.25*mid);cr=(1.-smoothstep(w*.3,w,k.edge))*open;raw=(1.-smoothstep(w*.9,w*1.6,k.edge))*open*sat(.55+.9*mid+.4*mic);}}
 float pore=smoothstep(.4,.9,spots(u,ivec2(n*2/3),.30,.35,31))*(1.-even);float sc=scuffs>.01?scuffs*max(hairs(u,ivec2(9),1.,.007,.3,33),hairs(u+.4,ivec2(23),.9,.012,.3,35)*.7):0.;
 float h=.62+relief*(.16*dome-.40*groove-.12*sub+.06*(r.x-.5))-.42*wr_-.55*cr-.12*pore*relief-.05*sc+.012*mic;
 float dark=sat(relief*.85*groove+.34*sub*relief+.75*wr_+cr+.5*pore*relief);float high=smoothstep(.52,.80,h+.08*slow);
 vec3 c=mix(c_main,c_deep,dark*.80);c*=1.+tones*(.22*slow+.08*mid)+.05*mic+.07*(r.y-.5);c=mix(c,c_worn,sat(worn*(high*smoothstep(-.25,.65,slow+.35*mid)+.25*smoothstep(.2,.9,slow)))*.75+.35*sc);c=mix(c,mix(c_worn,vec3(lum(c_worn))*1.3,.35),raw*.55*old);
 float ro=mix(.78,.30,shine)+.10*dark-.06*high*worn+.05*slow*tones+.03*mic+.14*max(sc,raw*old);float hh=h;
 if(quilt>.5){vec3 k=quilt_(u,int(quilt+.5),uSize,.0044,.00042);hh=.10+.74*k.x+.055*h-.05*k.z;c*=mix(1.,.72,k.z*.8);if(k.y>0.){hh=max(hh,.115+.05*k.y);c=c_thread*(.7+.4*k.y);ro=.62;}}
 if(holes>.5){int m=int(holes+.5);vec2 p=u*vec2(float(m),float(m)*1.0);p.x+=.5*mod(floor(p.y),2.);vec2 f=fract(p)-.5;float d=length(f)+.01*mid;float o=1.-smoothstep(.155,.195,d);hh=mix(hh,0.,o);c=mix(c,c_deep*.25,smoothstep(.215,.165,d));ro=mix(ro,.95,o);}
 s.col=c;s.h=sat(hh);s.rough=ro;s.ao=1.-.35*dark;
}
