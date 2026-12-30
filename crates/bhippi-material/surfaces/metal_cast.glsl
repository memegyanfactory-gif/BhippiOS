//! name: Cast metal
//! kind: metals
//! about: The grain of the sand mould, pits, and soft waves.
//! size: 0.35
//! deep: 0.0011
//! set grain 0.55 0..1 How coarse the mould was
//! set pits 0.2 0..1 Holes from gas
//! set worn 0.3 0..1 High places rubbed bright
//! color main #8e8f92 The metal
//! color deep #4a4a4c In the hollows
void surface(vec2 u,inout Surf s){
 float a=fbm(u,ivec2(26),5,.72,3);float b=fbm(u,ivec2(4),3,.5,9);float c=belly(u,ivec2(60),3,.7,15);
 float p=smoothstep(.15,.75,spots(bend(u,ivec2(20),2,.3,4),ivec2(24),.55*pits,.25,31));float p2=smoothstep(.1,.7,spots(u+.37,ivec2(56),.6*pits,.3,37));
 float peel=dents(u,ivec2(110),1.,9.,41);float h=.55+.13*b+grain*(.20*a+.13*(c-.5)+.30*(peel-.10))-.30*p-.20*p2;
 s.h=h;float top=smoothstep(.52,.78,h);s.metal=1.;
 s.col=mix(c_deep,c_main,smoothstep(.12,.62,h))*(1.+.25*top*worn);
 s.rough=mix(.62,.52,top)-.22*top*worn+.05*a;
}
