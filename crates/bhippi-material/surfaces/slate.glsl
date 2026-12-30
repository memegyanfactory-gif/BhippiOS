//! name: Split slate
//! kind: stones
//! about: Stone split along its beds: flat steps, thin leaves broken at the edges, a silky grain, rust here and there.
//! size: 1.2
//! deep: 0.010
//! needs: stone_tools
//! set steps 0.5 0..1 Few or many steps
//! set silk 0.5 0..1 Silky shine
//! set iron 0.3 0..1 Rust between the beds
//! set tones 0.5 0..1 Clouds of other tones
//! color main #4b4d50 The stone
//! color second #57554f Other beds
//! color light #75777a Broken edges
//! color iron #6b5644 Rust
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(2),5,.50,3);vec4 b=f4(u,ivec2(17),5,.62,23);vec4 c=f4(u,ivec2(200),2,.85,41);
 // Contour lines of a slow noise are where one bed breaks off.
 vec4 g=broken(u+.016*a.xy+.002*b.xy,ivec2(4,5),.95,24.,1.3,.25,11);vec4 g2=broken(u+.010*a.zw+.002*b.zw,ivec2(9,11),1.,22.,1.3,.25,13);float n=mix(2.5,7.,steps);float t=(.5+.26*a.x+.15*g.x)*n+.12*b.x+.03*c.x;float id=floor(t);float f=t-id;float t2=(.5+.22*a.y+.11*g2.x)*n*2.+.18*b.y+.05*c.y;float id2=floor(t2);float f2=t2-id2;float up=smoothstep(0.,.10,f);float up2=smoothstep(0.,.12,f2);
 vec4 r=r4(ivec2(int(id),3),31);vec4 r_=r4(ivec2(int(id)-1,3),31);vec4 k=r4(ivec2(int(id2),7),33);vec4 k_=r4(ivec2(int(id2)-1,7),33);
 float silkG=fbm(rot(.35)*u*1.,ivec2(9,120),3,.7,51);float bed=(id+up)/n;float bed2=(id2+up2)/(n*2.);
 float h=.5+.62*(bed-.5)+.26*(bed2-.5)+.10*g.x+.05*g2.x+.022*b.z+.012*c.z;float lip=(1.-smoothstep(.10,.34,f))*smoothstep(0.,.08,f);float lip2=(1.-smoothstep(.12,.34,f2))*smoothstep(0.,.10,f2);
 vec3 col=mix(c_main,c_second,sat(tones*(mix(r_.x,r.x,up)*.9+.35*a.z+.2*(mix(k_.x,k.x,up2)-.5)-.12)));col*=1.+.22*(mix(r_.y,r.y,up)-.5)+.14*(mix(k_.y,k.y,up2)-.5)+.08*b.w+.09*c.w+.05*silkG;
 col=over(col,c_light,.30*lip*(.5+.8*b.y)+.12*lip2);col=over(col,c_iron*(1.+.25*c.x),iron*smoothstep(.15,1.1,a.w+.5*b.w+.35*lip));col=over(col,c_main*.35,.55*(1.-smoothstep(0.,.05,f))+.35*(1.-smoothstep(0.,.06,f2)));
 s.col=col;s.h=h;s.rough=mix(.82,.52,silk)+.08*b.x+.05*silkG+.10*lip;s.ao=1.-.3*(1.-smoothstep(0.,.05,f));
}
