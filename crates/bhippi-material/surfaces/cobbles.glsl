//! name: Cobbles
//! kind: ground
//! about: Paving of small stones: rounded by carts and feet, sand or moss between them.
//! size: 1.3
//! deep: 0.022
//! set rows 0.6 0..1 Field stones (0) or setts in rows (1)
//! set round_ 0.55 0..1 How round they are worn
//! set gap 0.4 0..1 How wide the joints are
//! set worn 0.45 0..1 Polished by feet
//! set moss 0.15 0..1 Moss in the joints
//! color main #6f6a65 The stones
//! color second #8d8375 Other stones
//! color joint #4b4034 Sand in the joints
//! color moss #48592a Moss
void surface(vec2 u,inout Surf s){
 float e;vec4 r;vec2 to;float fine=fbm(u,ivec2(52),5,.7,3);float mid=fbm(u,ivec2(14),4,.6,5);
 if(rows<.5){Cel c=cel(bend(u,ivec2(12),3,.25,7),ivec2(11),.80,9);e=c.edge*uSize/11.;r=r4(c.id,11);to=-c.to;}
 else{ivec2 n=ivec2(12,12);vec2 p=u*vec2(n);float row=floor(p.y);vec4 k=r4(ivec2(0,int(row)),13);p.x+=k.x;p.x+=.22*sin(6.2831853*u.x*3.+k.y*9.)*1.;vec2 q=p+.05*vec2(fbm(u,ivec2(12),3,.6,15),fbm(u,ivec2(12),3,.6,17));vec2 i=floor(q);vec2 f=q-i;ivec2 id=wr(ivec2(i),n);r=r4(id,19);to=f-.5;
  vec2 size=vec2(uSize/12.);e=rimOf(to*2.,size,0.,.022);}
 float g=mix(.0015,.012,gap);float d=e-g+.0016*fine;float in_=smoothstep(-.001,.003,d);float dome=1.-pow(1.-sat(d/mix(.010,.034,round_)),2.4);
 float top=dome+.10*(r.x-.5)+dot(to,(r.yz-.5))*.22;float joint=.16+.05*fine+.05*mid;float h=mix(joint,.34+.50*top+.035*fine+.03*mid,in_);
 vec3 stone=mix(c_main,c_second,smoothstep(.35,.75,r.w))*(.80+.42*r.y);stone*=1.+.15*fine+.10*mid;vec3 j=c_joint*(1.+.30*fine);
 float mo=moss*smoothstep(-.2,.45,fbm(u,ivec2(6),4,.6,23))*(1.-in_*.85)*1.5+moss*.6*smoothstep(.02,.0,abs(d))*in_;j=mix(j,c_moss*(1.+.5*fine),sat(mo));stone=mix(stone,c_moss,sat(mo*.7)*in_);
 s.col=mix(j,stone,in_);s.h=h;s.rough=mix(.95,mix(.78,.42,worn*smoothstep(.55,1.,dome))+.06*fine,in_);s.ao=mix(.45,1.,smoothstep(-.004,.010,d));
}
