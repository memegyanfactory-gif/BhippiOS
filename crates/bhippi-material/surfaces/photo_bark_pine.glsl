//! name: Scots pine bark
//! kind: woods
//! about: Thick plates of an old pine with deep dark furrows, from a photograph.
//! picture: bark_pine
//! lay: own
//! needs photo_tools
//! set strong 1.0 0.4..1.8 How far its tones lie apart
//! set moss_ 0.0 0..1 Moss in the furrows
//! set wet_ 0.0 0..1 Rain on it, then water in the low places
//! set dry_ 0.0 -0.4..0.3 Duller or shinier
//! color main auto Its colour
//! color moss #46532a Moss
void surface(vec2 u,inout Surf s){
 Pic p=taken(u,s,c_main,strong,dry_);fills(u,s,p,moss_,c_moss,0.95,41);rained(u,s,p,wet_,0.60,47);
}
