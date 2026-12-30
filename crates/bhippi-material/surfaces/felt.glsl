//! name: Felt and velvet
//! kind: cloth
//! about: Pressed or standing fibres: felt, suede, velvet, flock.
//! size: 0.15
//! deep: 0.0006
//! set fibres 0.6 0..1 How far single fibres show
//! set stroke 0.3 0..1 Brushed this way and that
//! set pills 0.2 0..1 Little knots
//! color main #7a2f35 The cloth
//! color light #a85a5e Where it catches the light
//! look sheen=0.8
void surface(vec2 u,inout Surf s){
 float a=scratch(u,ivec2(18),.95,.030,.4,6.28,3);float b=scratch(u+.31,ivec2(26),.95,.036,.4,6.28,5);float c=scratch(u+.67,ivec2(40),.95,.05,.4,6.28,7);float d=scratch(u+.13,ivec2(33),.95,.045,.4,6.28,9);float f=max(max(a,b),max(c,d))*fibres;
 float fine=fbm(u,ivec2(120),3,.85,11);float st=smoothstep(-.25,.25,fbm(bend(u,ivec2(3),3,.7,13),ivec2(3,4),3,.5,15))-.5;float pill=smoothstep(.2,.9,spots(u,ivec2(24),.30*pills,.3,17));
 vec3 col=mix(c_main,c_light,sat(.25+.35*f+.22*fine+.55*stroke*st));s.col=col*(1.+.05*fbm(u,ivec2(4),4,.5,19));s.h=.42+.30*f+.12*fine+.35*pill+.05*st*stroke;s.rough=.96;
}
