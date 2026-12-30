//! name: Split slate
//! kind: stones
//! about: Stone split along its beds: flat faces, thin leaves broken off in steps with sharp edges, a silky grain, rust here and there.
//! size: 1.2
//! deep: 0.016
//! needs: stone_tools
//! set steps 0.5 0..1 Few or many steps
//! set silk 0.5 0..1 Silky shine
//! set iron 0.3 0..1 Rust between the beds
//! set tones 0.5 0..1 Clouds of other tones
//! color main #4a4a4a The stone
//! color second #545049 Other beds
//! color light #777674 Broken edges
//! color iron #6b5644 Rust
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(2,3),4,.42,3);vec4 b=f4(u,ivec2(19),4,.60,23);vec4 c=f4(u,ivec2(210),2,.85,41);
 // Faces that lie at their own height; where one is lower the leaves above it
 // broke off one after the other, so its edge is a stair of thin lines.
 vec4 g=broken(u+.022*a.xy+.0022*b.xy,ivec2(3,5),1.,30.,.55,.45,11);vec4 g2=broken(u+.012*a.zw+.0018*b.zw,ivec2(8,13),1.,26.,.6,.4,13);float n=mix(4.,11.,steps);
 float raw=.5+.34*g.x+.13*g2.x+.10*a.x;float t=raw*n+.05*b.x;float id=floor(t);float f=t-id;float up=smoothstep(.0,.16,f);float flat_=(id+up)/n;
 vec4 r=r4(ivec2(int(id),3),31);vec4 r_=r4(ivec2(int(id)-1,3),31);vec4 bed=mix(r_,r,up);float silkG=fbm(rot(.35)*u,ivec2(9,130),3,.7,51);
 float h=.5+.80*(flat_-.5)+.030*b.x+.012*b.z+.008*c.z+.010*silkG;float lip=smoothstep(0.,.10,f)*(1.-smoothstep(.12,.42,f));float under=1.-smoothstep(0.,.07,f);float edge=max(g.y,.6*g2.y);
 vec3 col=mix(c_main,c_second,sat(tones*(1.1*bed.x+.30*a.z-.22)));col*=1.+.20*(bed.y-.5)+.07*b.w+.07*c.w+.07*silkG+.07*a.y;col=over(col,c_light,.55*lip*(.35+.65*edge)*(.5+.6*b.y));col=over(col,c_iron*(1.+.25*c.x),iron*smoothstep(.10,1.0,a.w+.5*b.w+.45*edge-.2));col=over(col,c_main*.30,.55*under*edge);
 s.col=col;s.h=h;s.rough=mix(.84,.55,silk)+.07*b.x+.05*silkG+.10*lip*edge;s.ao=1.-.35*under*edge;
}
