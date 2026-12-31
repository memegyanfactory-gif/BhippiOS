//! name: Maple leaves
//! kind: ground
//! about: Bright leaves of a maple, freshly fallen, from a photograph.
//! picture: leaves_autumn
//! needs photo_tools
//! set strong 1.0 0.4..1.8 How far its tones lie apart
//! set earth_ 0.0 0..1 Earth washed over the leaves
//! set wet_ 0.0 0..1 Rain on it, then water in the low places
//! set dry_ 0.0 -0.4..0.3 Duller or shinier
//! color main auto Its colour
//! color earth #3d3026 Earth
void surface(vec2 u,inout Surf s){
 Pic p=taken(u,s,c_main,strong,dry_);fills(u,s,p,earth_,c_earth,0.95,41);rained(u,s,p,wet_,0.45,47);
}
