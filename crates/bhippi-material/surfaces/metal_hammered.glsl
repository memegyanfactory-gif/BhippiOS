//! name: Hammered metal
//! kind: metals
//! about: One round blow beside the other, each a shallow mirror of its own.
//! size: 0.24
//! deep: 0.0021
//! set even 0.5 0..1 How evenly the blows sit
//! set polish 0.75 0..1 How bright it is
//! set aged 0.25 0..1 Dark in the hollows
//! color main #c87a4c The metal
//! color deep #4c2c1c Tarnish in the hollows
void surface(vec2 u,inout Surf s){
 // Each blow a shallow bowl; where two meet a soft ridge is left.
 float j=1.-.6*even;vec2 q=bend(u,ivec2(6),2,.10,3);
 float d=dents(q,ivec2(10),j,16.,5);float e=dents(q+.21,ivec2(19),.95,18.,9);
 float h=sat(d*2.1+.02);h=mix(h,h*.75+.25*sat(e*2.1),.45);float fine=fbm(u,ivec2(120),3,.7,11);float hair=scratch(u,ivec2(14),.9,.008,.3,6.,13);
 s.h=.15+.70*h+.003*fine-.015*hair;s.metal=1.;
 float dark=aged*smoothstep(.55,.02,h)*(.45+.7*fb(u,ivec2(7),4,.6,17));
 s.col=mix(c_main,c_deep,sat(dark));
 s.rough=mix(.42,.10,polish)+.28*dark+.06*hair+.03*fine;
}
