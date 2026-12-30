//! name: Paper and card
//! kind: paper
//! about: Pressed fibres: writing paper, kraft, parchment, crumpled sheets, corrugated card.
//! size: 0.21
//! deep: 0.0008
//! needs cloth_tools
//! set crumple 0.0 0..1 How far it was crumpled
//! set folds 5 2..12 Big or small creases
//! set fibres 0.45 0..1 Fibres that show
//! set flecks 0.0 0..1 Dark flecks of wood
//! set stains 0.1 0..1 Stains, browner at their rims
//! set tooth 0.4 0..1 Smooth or rough
//! set flutes 0 0..60 Waves of corrugated card in a tile (0 none)
//! set open_ 0.0 0..1 The waves lie open, or under a sheet
//! set shine 0.1 0..1 Matt or calendered
//! color main #e6e2d8 The paper
//! color fibre #a79b82 Fibres and stains
//! color crease #f0ede6 Along the creases
//! look ior=1.5
// Creases of a sheet: pits with straight sides, each at another place. x: how
// deep, y: how near the ridge between two of them is.
vec2 pits_(vec2 u,ivec2 n,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);float a=9.;float b=9.;
 for(int i=0;i<25+Z0;i++){ivec2 g=ivec2(i%5-2,i/5-2);ivec2 w=wr(c+g,n);vec4 r=r4(w,s);vec4 e=r4(w,s+31);vec2 q=f-vec2(g)-r.xy;float t=r.z*6.2831853;vec2 d1=vec2(cos(t),sin(t));vec2 d2=vec2(cos(t+1.9+.5*e.x),sin(t+1.9+.5*e.x));vec2 d3=vec2(cos(t+4.1+.5*e.y),sin(t+4.1+.5*e.y));
  float z=max(dot(q,d1)*(.7+.6*e.z),max(dot(q,d2)*(.7+.6*e.w),dot(q,d3)))+.25*r.w;if(z<a){b=a;a=z;}else if(z<b)b=z;}
 return vec2(a,b-a);}
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),5+Z0,.58,3);float cloud=fbm(u,ivec2(34),4+Z0,.75,5);float fine=fbm(u,ivec2(330),2+Z0,.85,7);
 float f1=hairs(u,ivec2(38),1.,.014,.9,9);float f2=hairs(u+.37,ivec2(61),1.,.020,.9,11);float fib=fibres*(.6*f1+.5*f2);
 float h=.5;float ed=0.;if(crumple>.01){int k=int(folds);vec2 q=u+.012*vec2(gn(u,ivec2(7),13),gn(u,ivec2(7),15));vec2 a=pits_(q,ivec2(k),17);vec2 b=pits_(q+.29,ivec2(k*2),19);vec2 c=pits_(q+.61,ivec2(k*4),21);float m=.45+.75*sat(.5+slow);
  h=.5+crumple*(.42*(a.x-.45)-.24*(b.x-.45)*m+.13*(c.x-.45)*m);ed=crumple*sat((1.-smoothstep(0.,.030,a.y))*.9+(1.-smoothstep(0.,.045,b.y))*.55*m+(1.-smoothstep(0.,.07,c.y))*.3*m);}
 vec3 col=c_main*(1.+.030*cloud+.022*fine+.03*slow);col=mix(col,c_fibre,sat(.30*fib));
 if(flecks>.01){float w=smoothstep(.2,.7,spots(bend(u,ivec2(60),2+Z0,.5,23),ivec2(70),.22*flecks,.12,25));col=mix(col,c_fibre*.45,.75*w);}
 if(stains>.01){float z=fbm(bend(u,ivec2(3),3+Z0,.32,27),ivec2(2,3),5+Z0,.6,29);float in_=smoothstep(.10,.22,z);float rim=smoothstep(.02,.14,z)*(1.-smoothstep(.14,.30,z));float fox=smoothstep(.1,.7,spots(bend(u,ivec2(24),2+Z0,.5,31),ivec2(13),.35,.10,33));vec3 st=c_fibre/max(max(c_fibre.r,c_fibre.g),c_fibre.b);st=mix(vec3(lum(st)),st,.58)*.97;col*=mix(vec3(1),st,sat(stains*(.42*in_+.65*rim+.7*fox+.30*sat(slow))));}
 float w=0.;if(flutes>.5){float x=u.x*float(int(flutes+.5));float f=abs(fract(x)-.5)*2.;w=.5+.5*cos(6.2831853*x);if(open_>.5){h=mix(.10,.92,w)+.02*cloud;col*=mix(.70,1.05,smoothstep(0.,.55,w))*(1.-.05*f);}else{h+=.10*(w-.5);col*=1.+.035*(w-.5);}}
 col=mix(col,c_crease,ed*.55);s.col=col;s.h=sat(h+.020*tooth*(fine+.8*cloud)*(crumple>.01||flutes>.5?.5:1.)+.012*fib);s.rough=mix(.90,.45,shine)+.05*ed+.03*cloud;s.spec=.8;
}
