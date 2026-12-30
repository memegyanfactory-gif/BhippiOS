//! name: Flagstones
//! kind: ground
//! about: Broad flat stones of any shape, laid as they fit.
//! size: 2.2
//! deep: 0.018
//! set gap 0.4 0..1 How wide the joints are
//! set uneven 0.5 0..1 How uneven they are
//! set grass 0.2 0..1 Green in the joints
//! color main #8c8478 The stones
//! color second #6d6a69 Other stones
//! color joint #57493a The joints
//! color grass #51662a Green
void surface(vec2 u,inout Surf s){
 float fine=fbm(u,ivec2(80),5,.72,3);float mid=fbm(u,ivec2(9),5,.6,5);Cel c=cel(bend(u,ivec2(14),4,.16,7),ivec2(5),.85,9);vec4 r=r4(c.id,11);vec4 k=r4(c.id,13);
 float e=c.edge*uSize/5.;float g=mix(.004,.022,gap);float d=e-g+.004*mid+.0018*fine;float in_=smoothstep(-.0015,.004,d);float edge=1.-pow(1.-sat(d/.022),2.2);
 float flake=smoothstep(.0,.06,fbm(bend(u,ivec2(6),4,.6,15),ivec2(4),5,.58,17)+(k.x-.5)*.8);float top=.62+.16*(r.x-.5)*uneven*2.+uneven*(.06*mid+.05*flake+dot(-c.to,(r.yz-.5))*.16)+.018*fine;
 vec3 st=mix(c_main,c_second,smoothstep(.4,.7,r.w))*(.82+.36*k.y);st*=1.+.10*fine+.12*mid+.06*flake;vec3 j=c_joint*(1.+.3*fine);float gr=grass*smoothstep(-.3,.4,fbm(u,ivec2(7),4,.6,19));j=mix(j,c_grass*(1.+.6*fine),sat(gr*1.6));
 s.col=mix(j,st,in_);s.h=mix(.22+.10*fine+.10*gr,top*(.72+.28*edge),in_);s.rough=mix(.95,.76+.06*fine-.05*flake,in_);s.ao=mix(.4,1.,smoothstep(-.006,.014,d));
}
