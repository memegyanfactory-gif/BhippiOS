//! name: Cork
//! kind: woods
//! about: Pressed cork: soft grains with dark bits between.
//! size: 0.25
//! deep: 0.0009
//! set grain 0.5 0..1 How coarse it is
//! set dark_bits 0.5 0..1 How many dark bits
//! color main #b98a58 The cork
//! color dark #5b3a20 Dark bits
void surface(vec2 u,inout Surf s){
 int n=int(mix(46.,20.,grain));Cel a=cel(bend(u,ivec2(n),3,.45,3),ivec2(n),1.,5);Cel b=cel(bend(u,ivec2(n*2),3,.45,7),ivec2(n*2+5),1.,9);vec4 r=r4(a.id,11);vec4 q=r4(b.id,13);
 float fine=fbm(u,ivec2(90),4,.7,15);float bit=step(1.-.22*dark_bits,r.x)+step(1.-.20*dark_bits,q.x)*.8;float joint=max(1.-smoothstep(.01,.09,a.edge),.6*(1.-smoothstep(.01,.08,b.edge)));
 vec3 col=c_main*(1.+.42*(r.y-.5)+.28*(q.y-.5)+.10*fine);col=mix(col,c_dark,sat(bit*(.75+.3*fine)+.45*joint));
 s.col=col;s.h=.62+.14*(r.z-.5)+.12*(q.z-.5)-.34*joint-.16*bit+.06*fine;s.rough=.88;s.ao=1.-.35*joint;
}
