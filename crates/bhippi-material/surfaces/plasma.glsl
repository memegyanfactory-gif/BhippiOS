//! name: Plasma
//! kind: effects
//! about: Threads of lightning on dark glass.
//! size: 0.40
//! deep: 0.0002
//! set threads 0.5 0..1 How many
//! set fog 0.4 0..1 Glow between them
//! color main #8a4dff The threads
//! color second #20103a The dark
//! look glow=2.4 coat=1 coat_rough=0.02
void surface(vec2 u,inout Surf s){
 float t=0.;float f=0.;vec2 q=bend(u,ivec2(4),4,.8,3);for(int k=0;k<3;k++){int n=2+k*2;float a=abs(gn(q+vec2(.3,.17)*float(k),ivec2(n),5+k*7)+.18*gn(q,ivec2(n*4),6+k*7));float wide=mix(.012,.030,threads)/float(1+k);t=max(t,(wide/(a+wide*.6))*(1.-.22*float(k)));f+=exp(-a*7.)*.4;}
 t=sat(t*.62);float e=sat(t*t*1.25+f*fog*.35);s.col=mix(c_second,mix(c_main,vec3(1),smoothstep(.55,1.,t)),e);s.glow=e;s.h=.5;s.rough=.2;
}
