//! name: Carbon fibre
//! kind: composites
//! about: Bundles of black fibres woven two over, two under, under clear resin.
//! size: 0.06
//! deep: 0.00012
//! set tow 0.5 0..1 Wide or narrow bundles
//! set forged 0.0 0..1 Woven (0) or chopped and pressed (1)
//! set fibres 0.6 0..1 How far the fibres show
//! color main #2a2b2e The fibres
//! color second #141517 The other way
//! look coat=1 coat_rough=0.02 aniso=0.6 f0=0.09
void surface(vec2 u,inout Surf s){
 if(forged<.5){int m=int(mix(8.,20.,tow))/4*4;vec2 p=u*float(m);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c)-.5;ivec2 w=wr(c,ivec2(m));bool up=((w.x+w.y)%4)<2;float ac=up?f.x:f.y;float al=up?f.y:f.x;
  // Where a bundle dives under the next one it turns away from the eye.
  int near_=((up?(w.x+w.y):(w.x+w.y))%4);float along=(near_%2==0?al-.5:al+.5);float bow=1.-sq(along);float fib=gn(vec2(up?u.x:u.y,up?u.y:u.x),ivec2(m*22,5),3)*.5+gn(vec2(up?u.x:u.y,up?u.y:u.x),ivec2(m*40,9),5)*.45;float r=r1(up?ivec2(w.x,1):ivec2(w.y,2),7);
  float edge=smoothstep(.50,.42,abs(ac));vec3 col=mix(c_second,c_main,up?1.:.25);col*=1.+.45*fibres*fib+.25*(r-.5);col*=mix(.35,1.,edge)*mix(.65,1.15,bow);s.col=col;s.h=.3+.5*bow*edge+.05*fib;s.rough=.30+.08*fib*fibres;s.metal=0.;}
 else{float top=-1.;vec4 who=vec4(0);vec2 at=vec2(0);for(int k=0;k<4;k++){vec2 p=u*5.+vec2(.37,.61)*float(k);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);ivec2 w=wr(c+g,ivec2(5));vec4 r=r4(w,11+k*7);vec4 e=r4(w,13+k*7);vec2 q=rot(-r.z*6.28)*(f-vec2(g)-.5-(r.xy-.5)*.9);vec2 d=vec2(.72+.3*e.x,.16+.20*e.y)-abs(q);if(min(d.x,d.y)>0.&&r.w>top){top=r.w;who=e;at=q;}}}}
  float fib=sin(at.y*260.+who.w*40.)*.4+.6*sin(at.y*140.+3.*sin(at.x*4.)+who.z*30.);s.col=mix(c_second,c_main,who.z)*(1.+.25*fibres*fib)*(.6+.9*who.w);s.h=.3+.4*max(top,0.);s.rough=.24+.20*who.x;}
}
