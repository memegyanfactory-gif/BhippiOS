//! name: Wood
//! kind: woods
//! about: One sheet of wood, sawn along the trunk: rings, fibres, pores and knots.
//! size: 0.9
//! deep: 0.0006
//! lay: grain
//! needs wood_tools
//! set rings 0.5 0..1 How close the rings lie
//! set wild 0.55 0..1 Straight or wild grain
//! set knots 0.05 0..1 Knots
//! set pores 0.5 0..1 Open pores
//! set contrast 0.5 0..1 Dark rings against pale ones
//! set stripes 0.4 0..1 Slow stripes and clouds of tone
//! set relief 0.35 0..1 How far the hard rings stand out
//! set flecks 0.0 0..1 Bright rays across, as oak has them
//! set shine 0.35 0..1 Raw to polished
//! color light #b8956a Pale wood
//! color dark #8a6440 Dark rings
//! color knot #46301f Knots and pores
//! look aniso=0.2
void surface(vec2 u,inout Surf s){
 Wood w=wood(u,int(mix(70.,230.,rings)),wild,knots,pores,1.,3);
 float k=contrast*(w.ring*.95-.12)+stripes*(.62*w.tone)+.10*w.fibre;vec3 col=mix(c_light,c_dark,sat(.22+k));
 col*=1.+.075*w.fibre+stripes*.10*w.tone;col=mix(col,c_knot,sat(w.pore*(.42+.25*contrast)));
 vec3 kn=mix(mix(c_light,c_dark,.70)*vec3(1.02,.76,.55),c_knot,.10+.55*w.ring);col=mix(col,kn,w.knot);col=mix(col,c_knot*.6,.72*w.bark);
 col=mix(col,c_light*1.18,flecks*w.ray*(1.-w.knot)*.5);
 s.col=col;s.h=.58+relief*(.24*(w.ring-.35)+.16*w.fibre)-.36*w.pore*(.4+.6*relief)-.10*w.bark+.05*w.knot;
 s.rough=mix(.72,.24,shine)+.05*w.fibre+.16*w.pore-.06*w.ring-.08*flecks*w.ray+.04*w.tone;s.ao=1.-.35*w.pore;
}
