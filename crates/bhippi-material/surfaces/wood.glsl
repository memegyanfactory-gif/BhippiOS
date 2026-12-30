//! name: Wood
//! kind: woods
//! about: One sheet of wood, sawn along the trunk: rings, fibres, pores and knots.
//! size: 0.9
//! deep: 0.0007
//! needs wood_tools
//! set rings 0.45 0..1 How close the rings lie
//! set wild 0.55 0..1 Straight or wild grain
//! set knots 0.15 0..1 Knots
//! set pores 0.5 0..1 Open pores
//! set contrast 0.6 0..1 Dark against pale
//! set relief 0.4 0..1 How far the hard rings stand out
//! set flecks 0.0 0..1 Bright rays across, as oak has them
//! color light #c69c6d Pale wood
//! color dark #7c4d2a Dark rings
//! color knot #3d2214 Knots and pores
//! look aniso=0.25
void surface(vec2 u,inout Surf s){
 Wood w=wood(u,int(mix(7.,30.,rings)),wild*2.2,knots,pores,1.,3);
 vec3 col=mix(c_light,c_dark,sat(contrast*w.ring+.12*w.tone));col*=1.+.10*w.fibre+.09*w.tone;
 col=mix(col,c_knot,sat(.80*w.pore*(.4+.6*contrast)+w.knot*(.45+.35*w.ring)));col=mix(col,c_light*1.22,flecks*w.ray*(1.-w.knot)*.55);
 s.col=col;s.h=.55+relief*(.22*(w.ring-.4)+.13*w.fibre)-.34*w.pore*(.35+.65*relief)-.05*w.knot;
 s.rough=.56+.05*w.fibre+.14*w.pore-.07*w.ring-.10*flecks*w.ray;
}
