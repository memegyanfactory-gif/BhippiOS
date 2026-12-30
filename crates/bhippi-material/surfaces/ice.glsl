//! name: Ice
//! kind: ground
//! about: The ice of a lake: dark and clear, with white cracks that go deep, trapped bubbles, scratches of skates and blown snow.
//! size: 1.8
//! deep: 0.0025
//! needs: stone_tools
//! set cracks_ 0.6 0..1 Cracks
//! set bubbles 0.35 0..1 Bubbles frozen in
//! set milky 0.35 0..1 Clear or milky
//! set skates 0.25 0..1 Scratches of skates
//! set snow 0.3 0..1 Snow blown over it
//! color main #333e42 Deep, clear ice
//! color milk #8fa0a6 Milky ice
//! color white #d5dbdd Cracks and snow
//! look scatter=0.45 scatter_color=#a8bcc4 coat=1 coat_rough=0.05 ior=1.31
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(2),6,.55,3);vec4 b=f4(u,ivec2(18),5,.64,23);vec4 c=f4(u,ivec2(210),2,.9,41);float cloud=smoothstep(-.35,.9,a.x+.30*b.x);vec3 col=mix(c_main,c_milk,milky*cloud);col*=1.+.10*a.y+.05*b.y;
 // A crack is a thin line on top and a pale curtain that goes down beside it.
 vec4 w=f4(u,ivec2(6),5,.55,51);Cel p=cell(u+.012*w.xy+.0025*b.xy,ivec2(3),.95,11);vec4 r=r4(p.id,12);Cel q=cell(u+.31+.007*w.zw+.0015*b.xy,ivec2(8),1.,13);vec4 k=r4(q.id,14);
 float big=1.-smoothstep(.0015,.0065+.006*r.z,p.edge);float veil=sq(1.-smoothstep(.0,.06+.22*r.x,p.edge))*(.35+.65*r.y)*(.70+.45*b.z+.25*gn(rot(r.w*6.28)*u,ivec2(4,60),55));float small=(1.-smoothstep(.003,.014,q.edge))*smoothstep(.0,.45,a.z+.5*(k.x-.5));float haze=(1.-smoothstep(.0,.18,q.edge))*smoothstep(.0,.5,a.z+.4*(k.x-.5));
 col=over(col,c_white,cracks_*sat(.50*veil+.85*big+.34*small*(.5+k.y)+.16*haze));
 float bub=0.;if(bubbles>.01){float some=smoothstep(-.1,.6,a.w+.2*b.w);bub=max(smoothstep(.0,.35,spots(u+.002*b.xy,ivec2(26),.45*bubbles*some,.12,17)),.8*smoothstep(.0,.35,spots(u+.37,ivec2(64),.6*bubbles*some,.15,19)));col=over(col,c_white*.92,.60*bub);}
 float cut=0.;if(skates>.01){cut=skates*max(scratch(u,ivec2(3),.98,.0028,.4,6.28,21),max(scratch(u+.31,ivec2(5),.98,.0040,.4,6.28,23),.8*scratch(u+.13,ivec2(9),.95,.006,.4,6.28,25)));col=over(col,c_white*.9,.65*cut);}
 float lie=snow<.01?0.:smoothstep(.05,.75,a.y+.50*b.w+.16*c.x+snow*1.5-.95);col=mix(col,c_white*(1.+.04*c.y),lie);
 s.col=col;s.h=.45+.10*a.x+.04*b.x-.10*cracks_*big-.12*cut+.38*lie+.05*lie*c.x;s.rough=mix(.09+.10*milky*cloud+.05*b.x+.3*cut+.25*cracks_*big,.80,lie);s.spec=1.-.92*lie;
}
