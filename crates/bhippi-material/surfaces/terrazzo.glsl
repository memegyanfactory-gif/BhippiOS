//! name: Terrazzo
//! kind: stones
//! about: Broken chips of marble in cement, ground flat and polished.
//! size: 0.6
//! deep: 0.00015
//! needs: stone_tools
//! set chips 0.6 0..1 How many chips
//! set big 0.5 0..1 How big they are
//! set polish 0.85 0..1 How far it is polished
//! color main #c9c3b7 The cement
//! color one #84685c Chips
//! color two #4d5353 Chips
//! color three #dcd5c8 Chips
//! color four #9a8f7e Chips
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),4,.55,3);vec4 b=f4(u,ivec2(44),3,.7,23);vec4 c=f4(u,ivec2(280),2,.9,41);vec3 col=c_main*(1.+.05*a.x+.04*b.x+.07*c.x+.12*(sat(c.z-.4)-sat(-c.z-.4)));float in_=0.;float ro=0.;
 for(int k=2;k>=0;k--){int n=int(mix(1.7,.8,big)*(k==0?12.:k==1?27.:66.));float m=float(n)/uSize;Cel p=cell(u+float(k)*.31+.0011*b.xy+.0003*c.xy,ivec2(n),1.,11+k*5);vec4 r=r4(p.id,13+k*5);vec4 e=r4(p.id,14+k*5);float t=smoothstep(0.,.0005*m,p.edge-mix(.24,.05,chips)*(.45+1.1*e.x)-(k==0?.05:0.))*step(r.x,(k==0?.25:.35)+.6*chips);if(t<=0.)continue;
  vec3 q=r.y<.22?c_one:r.y<.42?c_two:r.y<.74?c_three:c_four;q*=.80+.40*r.z;float vein=abs(g4(u+e.zw,ivec2(26,17),19).x+.4*b.z);q=over(q,q*1.35+.02,.6*(1.-smoothstep(.0,.10,vein))*step(.5,e.y));q*=1.+.07*c.y+.09*b.w;col=mix(col,q,t);in_=max(in_,t);ro=(r.w-.5)*.03;}
 float pit=smoothstep(.3,.9,spots(u+.001*b.xy,ivec2(52),.10,.3,31));s.col=mix(col,col*.35,pit);s.h=.6+.12*in_*(1.-polish)-.3*pit;s.rough=mix(.65,.06,polish)+ro+.03*(1.-in_)+.2*pit;
}
