//! name: Path gravel
//! kind: ground
//! about: Crushed grey stones of a garden path, from a photograph.
//! picture: gravel
//! needs photo_tools
//! set strong 1.0 0.4..1.8 How far its tones lie apart
//! set earth_ 0.0 0..1 Earth trodden between the stones
//! set wet_ 0.0 0..1 Rain on it, then water in the low places
//! set dry_ 0.0 -0.4..0.3 Duller or shinier
//! color main auto Its colour
//! color earth #6b6257 Earth
void surface(vec2 u,inout Surf s){
 Pic p=taken(u,s,c_main,strong,dry_);fills(u,s,p,earth_,c_earth,0.95,41);rained(u,s,p,wet_,0.65,47);
}
