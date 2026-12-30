//! name: Stone with a net
//! kind: gems
//! about: Turquoise and lapis: one deep colour, a net of dark veins, gold sparks of pyrite.
//! size: 0.07
//! deep: 0.00006
//! set net 0.5 0..1 A net of dark veins
//! set sparks 0.0 0..1 Sparks of pyrite
//! set clouds 0.5 0..1 Lighter and darker places
//! color main #3aa39a The stone
//! color second #0f6a4a Its other tone
//! color line #2a2018 Veins
//! color light #d8b45a Sparks
//! look coat=1 coat_rough=0.03 coat_bump=0.2 ior=1.6
void surface(vec2 u,inout Surf s){
 float slow=fb(bend(u,ivec2(3),4,.55,3),ivec2(3),5,.6,5);float fine=fbm(u,ivec2(90),3,.7,7);vec3 col=mix(c_second,c_main,mix(.7,smoothstep(.15,.75,slow),clouds));float h=.5;float v=0.;float p=0.;
 if(net>0.){float a=ridge(bend(u,ivec2(6),3,.6,43),ivec2(5),4,.55,45);float w=mix(.95,.66,net);v=smoothstep(w,w+.12,a);Cel c=cel(bend(u,ivec2(9),3,.7,47),ivec2(8),.95,49);v=max(v,(1.-smoothstep(.01+.05*slow,.03+.12*slow,c.edge))*smoothstep(1.-net,1.25-net,fb(u,ivec2(4),3,.5,51)));col=mix(col,c_line*(1.+.4*fine),v*.92);h-=.35*v;}
 if(sparks>0.){p=max(spots(u+.02*vec2(gn(u,ivec2(30),53),gn(u,ivec2(30),54)),ivec2(23),.22*sparks,.10,55),spots(u,ivec2(61),.18*sparks,.2,57));p=smoothstep(.05,.2,p)*smoothstep(.42,.75,fb(u,ivec2(4),4,.6,59));col=mix(col,c_light,p);}
 s.col=col*(1.+.04*fine);s.h=h;s.rough=mix(.10+.10*v,.28,p);s.metal=p;s.ao=1.;s.spec=1.;
}
