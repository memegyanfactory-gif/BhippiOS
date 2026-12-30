//! name: Water
//! kind: liquids
//! about: The face of water: long waves with small ones riding on them.
//! size: 1.2
//! deep: 0.060
//! set waves 0.4 0..1 Long waves
//! set ripples 0.3 0..1 Small ripples from the wind
//! color main #7fc4d0 Its colour: what is left of white light after its own depth
//! lay: top
//! look coat=0 ior=1.333 glass=1 glass_depth=2
void surface(vec2 u,inout Surf s){
 // Sharp crests, broad troughs: each wave pushes the next ones together.
 vec2 p=bend(u,ivec2(2),3,.22,9);float h=0.;float w=0.;float a=1.;
 for(int k=0;k<7;k++){vec4 r=r4(ivec2(k,1),3);vec2 d=normalize(vec2(1.,(r.x-.5)*(1.4+.8*float(k))));vec2 f=floor(d*(1.6+1.55*float(k*k)*.32+float(k))+.5);if(f.x==0.&&f.y==0.)f.x=1.;float x=6.2831853*(dot(p,f)+r.y);float e=exp(sin(x)-1.);h+=a*e*(k<3?waves:mix(waves*.5,ripples,.7));w+=a;p-=normalize(f)*cos(x)*e*a*.012*(k<3?waves:ripples);a*=.72;}
 h/=w*.55;float fine=belly(bend(u,ivec2(6),3,.4,5),ivec2(16),4,.55,7);h=h*.8+.16*ripples*(1.-fine);
 s.col=c_main;s.h=sat(.10+h*.8);s.rough=.03;s.ao=1.;
}
