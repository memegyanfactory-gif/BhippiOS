//! name: Lava stone
//! kind: stones
//! about: Stone that was foam: bubbles of every size cut open, sharp rims between them; also pumice and rough basalt.
//! size: 0.5
//! deep: 0.018
//! needs: stone_tools
//! set holes 0.7 0..1 How full of bubbles
//! set lumps 0.5 0..1 Flat or lumpy
//! set red 0.3 0..1 Red where the iron rusted
//! color main #45413f The stone
//! color second #6a4a3f Rusted places
//! color light #67625d Rims
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.56,3);vec4 b=f4(u,ivec2(22),5,.64,23);vec4 c=f4(u,ivec2(200),2,.85,41);vec2 q=u+.0045*b.xy;float some=.75+.45*a.y;float d=0.;
 float x=spots(q,ivec2(11),.42*holes*some,.25,11);d=max(d,sqrt(sat(1.-sq(1.-x)))*1.);x=spots(q+.37,ivec2(27),.62*holes*some,.25,13);d=max(d,.72*sqrt(sat(1.-sq(1.-x))));x=spots(q+.71+.002*b.zw,ivec2(61),.75*holes*some,.25,15);d=max(d,.46*sqrt(sat(1.-sq(1.-x))));x=spots(q+.13,ivec2(135),.75*holes,.3,17);d=max(d,.26*sqrt(sat(1.-sq(1.-x))));
 vec4 f=broken(u+.01*a.xy,ivec2(6),1.,14.,1.4,.15,19);float h=.72+lumps*(.16*a.x+.12*f.x)+.05*b.x+.025*c.x-.62*d;
 float rim=smoothstep(.02,.12,d)*smoothstep(.40,.14,d);vec3 col=mix(c_main,c_second,red*smoothstep(-.1,.9,a.z+.4*b.z));col*=1.+.15*b.w+.13*c.y+.20*(sat(c.z-.35)-sat(-c.z-.35))+.12*(f.z-.5);col=over(col,c_light,.45*(1.-smoothstep(.0,.10,d))*smoothstep(-.5,.7,b.y));col=over(col,c_main*.30,.80*smoothstep(.10,.75,d));
 s.col=col;s.h=h;s.rough=.93;s.ao=1.-.45*smoothstep(.1,.8,d);
}
