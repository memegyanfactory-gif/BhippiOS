//! name: Cobbles
//! kind: ground
//! about: Paving of small stones: rounded by carts and feet, sand or moss between them.
//! size: 1.3
//! deep: 0.026
//! lay: up
//! needs: stone_tools
//! set rows 0.6 0..1 Field stones (0) or setts in rows (1)
//! set round_ 0.55 0..1 How round they are worn
//! set gap 0.4 0..1 How wide the joints are
//! set worn 0.45 0..1 Polished by feet
//! set moss 0.15 0..1 Moss in the joints
//! color main #6b6762 The stones
//! color second #7f7568 Other stones
//! color joint #4b4034 Sand in the joints
//! color moss #464a2b Moss
void surface(vec2 u,inout Surf s){
 float e;vec4 r;vec2 to;vec4 A=f4(u,ivec2(14),4,.6,3);vec4 B=f4(u,ivec2(52),5,.7,23);vec4 S=f4(u,ivec2(3),4,.55,31);float fine=B.x;float mid=A.x;
 if(rows<.5){Cel c=cell(u+.018*A.zw,ivec2(11),.80,9);e=c.edge*uSize/11.;r=r4(c.id,11);to=-c.to;}
 else{vec2 q=u*12.+.045*A.yz;int row=((int(floor(q.y))%12)+12)%12;vec3 l=lengths(q.x+7.*r1(ivec2(0,row),13),12,.62,row,17);vec2 f=vec2(l.x,fract(q.y));r=r4(ivec2(int(l.z),row),19);to=f-.5;
  vec2 size=vec2(l.y,1.)*uSize/12.;e=rimOf(to*2.,size,0.,.020)-.0035*r.x;}
 float g=mix(.0010,.009,gap);float d=e-g+.0006*fine+.0012*mid;float in_=smoothstep(-.0015,.006,d);float dome=1.-pow(1.-sat(d/mix(.010,.034,round_)),2.4);
 float top=dome+.10*(r.x-.5)+dot(to,(r.yz-.5))*.26;float joint=.16+.05*fine+.05*mid;float h=mix(joint,.34+.50*top+.035*fine+.03*mid,in_);
 vec3 stone=mix(c_main,c_second,smoothstep(.35,.75,r.w))*(.80+.42*r.y);stone*=mix(vec3(1),vec3(1.08,1.,.90),r.y);stone*=1.+.13*fine+.10*mid+.08*S.y+.09*B.y;stone*=1.-.35*smoothstep(.1,1.1,S.z+.4*A.y);vec3 j=c_joint*(1.+.30*fine);
 float mo=moss*smoothstep(-.3,.5,S.x+.3*A.w)*(1.-in_*.85)*1.5+moss*.6*smoothstep(.02,.0,abs(d))*in_;j=mix(j,c_moss*(1.+.5*fine),sat(mo));stone=mix(stone,c_moss,sat(mo*.7)*in_);
 s.col=mix(j,stone,in_);s.h=h;s.rough=mix(.95,mix(.78,.42,worn*smoothstep(.55,1.,dome))+.06*fine,in_);s.ao=mix(.45,1.,smoothstep(-.004,.010,d));
}
