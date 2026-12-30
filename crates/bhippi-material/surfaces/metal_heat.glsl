//! name: Heat coloured metal
//! kind: metals
//! about: Steel or titanium that was hot: straw, purple, blue and pale blue bands, from the thin film of oxide.
//! size: 0.4
//! deep: 0.00005
//! lay: grain
//! set hot 0.6 0..1 How hot it got
//! set bands 0.6 0..1 One place or bands
//! set polish 0.7 0..1 Dull or bright
//! set scale_ 0.15 0..1 Grey scale where it was hottest
//! color main #b9b6b0 The metal
void surface(vec2 u,inout Surf s){
 float slow=fbm(bend(u,ivec2(2),4,.5,3),ivec2(2,3),5,.55,5);float fine=gn(u,ivec2(3,320),7)*.6+gn(u,ivec2(8,180),9)*.4;float grain=fbm(u,ivec2(120),3,.8,11);
 float t=.5-.5*cos(6.2831853*(u.x*1.+.05*slow));t=mix(.62+.3*slow,t,bands);t=sat(t*(.35+.95*hot)+.10*slow+.012*fine);
 // The film grows from nothing to some 100 nanometres; what it takes away of each colour.
 float d=mix(0.,118.,smoothstep(.12,1.,t));vec3 ph=12.566371*2.45*d/vec3(612.,549.,465.);vec3 a=.5+.5*cos(ph);vec3 col=mix(vec3(1.),mix(vec3(.16,.13,.20),vec3(1.06),a),smoothstep(2.,26.,d));
 float grey=scale_*smoothstep(.80,1.,t)*(.6+.5*grain);col=mix(col,vec3(.50,.52,.54),grey);
 s.metal=1.;s.col=c_main*col*(1.+.03*fine);s.h=.5+.16*fine+.05*grain;s.rough=mix(.48,.13,polish)+.04*fine+.22*grey+.03*slow;
}
