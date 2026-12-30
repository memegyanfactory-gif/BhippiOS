//! name: Hammered metal
//! kind: metals
//! about: One round blow beside the other, each a shallow mirror of its own.
//! size: 0.24
//! deep: 0.0019
//! set even 0.45 0..1 How evenly the blows sit
//! set polish 0.75 0..1 How bright it is
//! set aged 0.25 0..1 Dark in the hollows
//! color main #c87a4c The metal
//! color deep #4c2c1c Tarnish in the hollows
void surface(vec2 u,inout Surf s){
 // Every blow leaves a shallow bowl; between two of them the metal stands up in a soft ridge.
 float j=1.-.75*even;ivec2 n=ivec2(13);vec2 q=u+.0012*vec2(gn(u,ivec2(17),3),gn(u,ivec2(17),4));Cel c=cel(q,n,j,5);vec4 r=r4(c.id,7);float bowl=dents(q,n,j,22.,5);vec2 lean=(r.xy-.5)*.55;
 float in_=smoothstep(.0,.30,c.edge);float h=.12+1.55*sat(bowl+.02)+in_*(dot(c.to,lean)+.10*(r.z-.5));float fine=fbm(u,ivec2(90),3,.7,11);float hair=scratch(u,ivec2(14),.9,.006,.3,6.,13);float dull=fb(u,ivec2(5),5,.6,17);
 float rim=1.-smoothstep(.0,.16,c.edge);
 s.h=sat(h)+.004*fine-.012*hair;s.metal=1.;
 float dark=aged*sat(.75*smoothstep(.30,.85,dull)+.55*rim*(.4+dull)+.12*fine-.18);
 s.col=mix(c_main,c_deep,sat(dark));
 s.rough=mix(.44,.085,polish)+.34*dark+.05*hair+.025*fine+.05*dull*(1.-polish);
}
