//! name: Flagstones
//! kind: ground
//! about: Broad flat stones of any shape, laid as they fit.
//! size: 2.2
//! deep: 0.018
//! lay: up
//! needs: stone_tools
//! set gap 0.4 0..1 How wide the joints are
//! set uneven 0.5 0..1 How uneven they are
//! set grass 0.2 0..1 Green in the joints
//! color main #8c8478 The stones
//! color second #6d6a69 Other stones
//! color joint #57493a The joints
//! color grass #474d2c Green
void surface(vec2 u,inout Surf s){
 vec4 A=f4(u,ivec2(9),5,.62,3);vec4 B=f4(u,ivec2(80),4,.72,23);vec4 S=f4(u,ivec2(3),5,.56,31);float fine=B.x;float mid=A.x;Cel c=cell(u+.011*A.zw,ivec2(5),.85,9);vec4 r=r4(c.id,11);vec4 k=r4(c.id,13);
 float e=c.edge*uSize/5.;float g=mix(.004,.022,gap);float d=e-g+.0045*mid+.0006*fine-.010*smoothstep(.35,1.2,A.y+.4*S.z);float in_=smoothstep(-.002,.007,d);float edge=1.-pow(1.-sat(d/.022),2.2);
 float flake=smoothstep(.0,.06,S.x+.30*A.y+(k.x-.5)*.8);float top=.62+.16*(r.x-.5)*uneven*2.+uneven*(.06*mid+.05*flake+dot(-c.to,(r.yz-.5))*.16)+.024*fine+.02*B.z;
 vec3 st=mix(c_main,c_second,smoothstep(.4,.7,r.w))*(.82+.36*k.y);st*=mix(vec3(1),vec3(1.09,1.,.88),k.z);st*=1.+.09*fine+.10*mid+.07*flake+.09*S.z+.08*B.y;st*=1.-.38*smoothstep(.1,1.2,S.w+.4*A.y);vec3 j=c_joint*(1.+.3*fine);float gr=grass*smoothstep(-.4,.5,S.y+.3*A.w);j=mix(j,c_grass*(1.+.6*fine),sat(gr*1.6));
 s.col=mix(j,st,in_);s.h=mix(.22+.10*fine+.10*gr,top*(.72+.28*edge),in_);s.rough=mix(.95,.76+.06*fine-.05*flake,in_);s.ao=mix(.4,1.,smoothstep(-.006,.014,d));
}
