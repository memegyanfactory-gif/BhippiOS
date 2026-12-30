//! name: Tarnished metal
//! kind: metals
//! about: A thin film of sulphide or oxide has grown on it: yellow, brown, violet, blue, and dark where it is thickest.
//! size: 0.35
//! deep: 0.00004
//! set grown 0.5 0..1 How far it has grown
//! set clouds 0.6 0..1 Even or in clouds
//! set polish 0.72 0..1 Dull or bright
//! set hairlines 0.35 0..1 Fine scratches, bright again
//! color main #d8d6d2 The metal
//! color dark #2a2422 Where it is thickest
void surface(vec2 u,inout Surf s){
 float slow=fbm(bend(u,ivec2(3),4,.7,3),ivec2(3),6,.60,5);float mid=fbm(bend(u,ivec2(9),3,.5,7),ivec2(11),5,.65,9);float fine=fbm(u,ivec2(130),3,.8,11);
 float line=max(scratch(u,ivec2(7),.95,.005,.25,2.6,31),max(scratch(u+.31,ivec2(13),.95,.006,.3,5.,37),.7*scratch(u+.13,ivec2(27),.9,.011,.2,6.2,41)))*hairlines;
 float g=sat(grown*1.05+clouds*(.24*slow+.11*mid)+.03*fine);g*=1.-.55*line;float d=66.*g;
 vec3 ph=12.566371*2.6*d/vec3(612.,549.,465.);vec3 a=.5+.5*cos(ph);vec3 film=mix(vec3(1.),mix(vec3(.30,.23,.20),vec3(1.02),a),smoothstep(1.,26.,d));film=mix(vec3(dot(film,vec3(.3,.5,.2))),film,.78);
 vec3 col=c_main*film;col=mix(col,c_dark,smoothstep(.60,1.05,g+.16*mid+.10*slow)*.80);
 s.metal=1.;s.col=col*(1.+.03*fine);s.h=.5+.05*fine-.2*line;s.rough=mix(.48,.09,polish)+.16*smoothstep(.35,1.,g)+.05*mid*g+.04*line;
}
