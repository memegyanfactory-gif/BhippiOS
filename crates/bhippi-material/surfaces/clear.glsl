//! name: Clear stuff
//! kind: glass
//! about: The skin of glass, ice, resin or a liquid: smooth, wavy, frosted, with bubbles just under it.
//! size: 0.30
//! deep: 0.0012
//! set waves 0.05 0..1 How uneven the skin is
//! set frost 0.0 0..1 How dull it is
//! set bubbles 0.0 0..1 Bubbles
//! set smears 0.12 0..1 Finger marks
//! color main #f4faf7 Its colour: what is left of white light after its own depth
//! look coat=0 ior=1.52 glass=1 glass_depth=0.1
float smearsOf(vec2 u){float t=0.;for(int k=0;k<2;k++){t=max(t,spots(bend(u,ivec2(4),2,.3,31+k),ivec2(5+k*2),.35,.4,33+k*7)*(.5+.5*sin(120.*fbm(u,ivec2(3+k),2,.5,37+k))));}return sat(t);}
void surface(vec2 u,inout Surf s){
 float a=gn(u,ivec2(3),3)+.45*gn(u,ivec2(7),5)+.18*gn(bend(u,ivec2(9),2,.3,7),ivec2(17),9);float h=.5+.34*waves*a;
 float grain=frost>0.?fbm(u,ivec2(260),2,.8,11):0.;float smear=smearsOf(u);float b=0.;float rim=0.;
 if(bubbles>0.){for(int k=0;k<3;k++){int n=9+k*13;float v=spots(u+vec2(.17,.31)*float(k),ivec2(n),bubbles*(.12+.13*float(k)),.10,21+k*5);b=max(b,sqrt(sat(v*2.-v*v))*(1.-.25*float(k)));rim=max(rim,smoothstep(.0,.10,v)*(1.-smoothstep(.10,.34,v)));}}
 h-=.32*b*bubbles;h+=.02*frost*grain;
 s.col=c_main*(1.-.03*rim);s.h=h;s.rough=sat(.03+.62*frost*(1.+.10*grain)+.05*smear*smears);s.ao=1.;s.spec=1.;s.glow=1.;
}
