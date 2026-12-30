//! name: Granite cliff
//! kind: stones
//! about: Broken grey granite in ledges with rusty cracks, from a photograph.
//! picture: rock_cliff
//! lay: up
//! needs photo_tools
//! set strong 1.0 0.4..1.8 How far its tones lie apart
//! set moss_ 0.0 0..1 Moss in the cracks
//! set wet_ 0.0 0..1 Rain on it, then water in the low places
//! set dry_ 0.0 -0.4..0.3 Duller or shinier
//! color main auto Its colour
//! color moss #46532a Moss
void surface(vec2 u,inout Surf s){
 Pic p=taken(u,s,c_main,strong,dry_);fills(u,s,p,moss_,c_moss,0.95,41);rained(u,s,p,wet_,0.75,47);
}
