//! name: Chocolate
//! kind: food
//! about: A cast bar in pieces, with rounded rims, a trace of bloom and small scratches.
//! size: 0.16
//! deep: 0.006
//! needs cloth_tools
//! set across_ 4 0..12 Pieces across a tile (0 smooth)
//! set tall_ 6 1..16 Pieces up a tile
//! set raised 0.5 0..1 A second step on every piece
//! set bloom 0.25 0..1 White bloom
//! set scuffs 0.35 0..1 Scratches and chips
//! set gloss 0.6 0..1 Dull to glossy
//! color main #3b2015 The chocolate
//! color light #6b4634 Bloom, scratches
//! look scatter=0.10 scatter_color=1,0.45,0.25
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),4+Z0,.55,3);float mid=fbm(u,ivec2(18),4+Z0,.6,5);float fine=fbm(u,ivec2(190),3+Z0,.75,7);float h=.72;float in_=1.;vec4 r=vec4(.5);
 if(across_>.5){ivec2 n=ivec2(int(across_+.5),int(tall_+.5));Block b=block(u,n,0.,vec2(uSize));r=r4(b.id,9);float d=rimOf(b.in_,b.size,.0006,.0024);in_=smoothstep(0.,.0052,d);float up=smoothstep(0.,.0048,d);h=.10+.62*up;if(raised>.01){float e=rimOf(b.in_,b.size,.0085,.0025);h+=.16*raised*smoothstep(-.0012,.0014,e);h-=.07*raised*exp(-sq((e-.0055)/.0007));}h+=.02*(r.x-.5);}
 float bub=smoothstep(.35,.8,spots(u,ivec2(34),.05,.25,11));float sc=scuffs*max(hairs(u,ivec2(11),1.,.006,.35,13),.7*hairs(u+.4,ivec2(27),1.,.009,.35,15));float chip=scuffs*smoothstep(.12,.5,spots(bend(u,ivec2(40),2+Z0,.6,17),ivec2(22),.10,.15,19));
 float bl=bloom*smoothstep(-.1,.75,slow+.45*mid+.15*fine);vec3 c=c_main*(1.+.06*slow+.05*mid+.04*fine+.08*(r.y-.5));c=mix(c,c_light,sat(.45*bl+.42*sc+.55*chip));c*=mix(.72,1.,in_);
 s.col=c;s.h=sat(h-.05*bub-.05*chip-.012*sc+.005*mid+.004*fine);s.rough=mix(.62,.24,gloss)+.22*bl+.20*sc+.25*chip+.05*mid;
}
