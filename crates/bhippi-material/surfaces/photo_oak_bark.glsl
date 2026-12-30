//! name: Old oak bark
//! kind: woods
//! about: Ridges and furrows of a very old trunk, from a photograph.
//! picture: oak_bark
//! lay: own
//! needs photo_tools
//! set strong 1.0 0.4..1.8 How far its tones lie apart
//! set furrows 0.35 0..1 How dark it is in the furrows
//! set lichen 0.0 0..1 More grey green lichen on the ridges
//! set moss 0.0 0..1 Moss that grows out of the furrows
//! set rough_ 0.0 -0.4..0.2 Wetter or drier
//! color main auto Its colour
//! color moss #48552a Moss
//! color lichen #9aa38c Lichen
void surface(vec2 u,inout Surf s){
 Pic p=pic(u);vec3 col=recolour(p.col,c_main,strong);col*=mix(1.,mix(.45,1.,smoothstep(.05,.55,p.h)),furrows);
 float n=fbm(bend(u,ivec2(8),3,.6,31),ivec2(6),5,.64,33),li=lichen*smoothstep(.05,.45,n+.45*(p.h-.55));col=mix(col,c_lichen*(.75+.5*lum(p.col)/lum(AVG)),sat(li*1.2));
 float mo=moss*smoothstep(.70,.20,p.h+.35*fbm(u,ivec2(7),4,.6,37));col=mix(col,c_moss*(.55+.6*vn(u,ivec2(300),39)),sat(mo*1.4));
 s.col=col;s.h=p.h;s.slope=p.slope;s.rough=sat(p.rough+rough_);s.ao=mix(1.,p.ao,.6);
}
