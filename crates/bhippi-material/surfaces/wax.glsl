//! name: Wax and soap
//! kind: food
//! about: Smooth and glowing from inside: candle wax with drops that ran down, worn soap.
//! size: 0.14
//! deep: 0.0022
//! lay: up
//! needs cloth_tools
//! set runs 0.0 0..1 Drops that ran down and set
//! set dents_ 0.3 0..1 Dents and finger marks
//! set marbled 0.0 0..1 A second colour stirred in
//! set scuffs 0.25 0..1 Fine scratches, dust pressed in
//! set bubbles 0.1 0..1 Small bubbles
//! set shine 0.5 0..1 Dull to polished
//! color main #e2d6bd The wax
//! color second #cdb98f Stirred in, in the depth
//! color dirt #8d7f69 Dust in the scratches
//! look ior=1.44 scatter=0.8 scatter_color=1,0.72,0.45
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),4+Z0,.55,3);float mid=fbm(u,ivec2(11),3+Z0,.55,5);float fine=fbm(u,ivec2(210),3+Z0,.75,7);float h=.42+.10*slow+.05*mid;float run_=0.;float c_run=0.;
 if(runs>.01){for(int k=0;k<4+Z0;k++){int n=5+k*2;float x=u.x*float(n)+.35*float(k)+.30*gn(u,ivec2(n,3),9+k);int id=int(floor(x));id=((id%n)+n)%n;vec4 r=r4(ivec2(id,k),11);if(r.x>runs*.9)continue;float f=(fract(x)-.5)/(.24+.24*r.y);float y=fract(u.y+r.z);float l=.30+.55*r.w;float tip=y;// 0 at the drop, l at its spring
   float w=f/mix(1.,.62,smoothstep(.05,.16,tip));if(abs(w)<1.&&tip<l){float z=sqrt(1.-w*w)*sqrt(sat(1.-sq(max(.045-tip,0.)/.045)-.35*w*w*step(tip,.045)))*(1.-smoothstep(l*.45,l,tip))*(.55+.45*exp(-sq((tip-.07)/.05)));run_=max(run_,z*(.6+.4*r.y));}}h+=.56*run_;c_run=run_;}
 float dn=dents_>.01?dents_*(smoothstep(0.,.9,spots(bend(u,ivec2(6),2+Z0,.5,21),ivec2(7),.5,.35,23))*.10+.05*mid):0.;h-=dn;float sc=scuffs*max(hairs(u,ivec2(10),1.,.005,.4,25),.8*hairs(u+.4,ivec2(24),1.,.008,.4,27));float bu=smoothstep(.3,.8,spots(u,ivec2(40),.10*bubbles,.2,29));
 float mb=marbled>.01?smoothstep(-.12,.25,gn(bend(bend(u,ivec2(3),3+Z0,.9,31),ivec2(4),3+Z0,.7,33),ivec2(2,5),35)):0.;vec3 c=mix(c_main,c_second,sat(marbled*mb*.9+.14*slow+.10));c*=1.+.025*fine+.03*mid;c=mix(c,c_second*.92,.45*smoothstep(.02,.16,c_run)*smoothstep(.45,.10,c_run));c=mix(c,c_dirt,sat(.45*sc+.4*bu));
 s.col=c;s.h=sat(h-.010*sc-.05*bu+.003*fine);s.rough=mix(.58,.24,shine)+.14*sc+.07*mid+.04*slow+.03*fine;
}
