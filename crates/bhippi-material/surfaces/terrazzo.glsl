//! name: Terrazzo
//! kind: stones
//! about: Chips of marble in cement, ground flat and polished.
//! size: 0.6
//! deep: 0.00015
//! set chips 0.6 0..1 How many chips
//! set big 0.5 0..1 How big they are
//! set polish 0.85 0..1 How far it is polished
//! color main #d9d4ca The cement
//! color one #a8583c Chips
//! color two #3f4a4d Chips
//! color three #e9e3d6 Chips
void surface(vec2 u,inout Surf s){
 vec3 col=c_main*(1.+.05*fbm(u,ivec2(60),4,.7,3)+.03*fbm(u,ivec2(4),3,.5,5));float in_=0.;float ro=0.;
 for(int k=0;k<3;k++){int n=int(mix(1.6,.75,big)*(k==0?14.:k==1?27.:54.));Cel c=cel(bend(u+float(k)*.31,ivec2(n*2),2,.35,7+k),ivec2(n),1.,11+k*5);vec4 r=r4(c.id,13+k*5);vec4 e=r4(c.id,14+k*5);float t=smoothstep(.0,.02,c.edge-mix(.24,.06,chips)*(.6+e.x))*step(r.x,.35+.6*chips);
  vec3 a=r.y<.33?c_one:r.y<.66?c_two:c_three;a*=.78+.46*r.z;a*=1.+.10*sin(dot(c.to,e.yz-.5)*60.+6.*e.w)+.07*fbm(u,ivec2(40),3,.6,17);if(t>in_){col=mix(col,a,t);in_=max(in_,t);ro=(r.w-.5)*.03;}}
 float pit=smoothstep(.3,.9,spots(u,ivec2(46),.12,.3,31));s.col=mix(col,col*.35,pit);s.h=.6+.12*in_*(1.-polish)-.3*pit;s.rough=mix(.65,.06,polish)+ro+.03*(1.-in_)+.2*pit;
}
