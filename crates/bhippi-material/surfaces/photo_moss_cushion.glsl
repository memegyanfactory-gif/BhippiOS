//! name: Star moss
//! kind: ground
//! about: Thousands of small feathery stems, from a photograph.
//! picture: moss_cushion
//! needs photo_tools
//! look sheen=.2 sheen_color=#a9b27c scatter=.18 scatter_color=#8c9c4a
//! set strong 1.0 0.4..1.8 How far its tones lie apart
//! set earth_ 0.0 0..1 Earth that shows between the stems
//! set wet_ 0.0 0..1 Rain on it, then water in the low places
//! set dry_ 0.0 -0.4..0.3 Duller or shinier
//! color main auto Its colour
//! color earth #3d3026 Earth
void surface(vec2 u,inout Surf s){
 Pic p=taken(u,s,c_main,strong,dry_);fills(u,s,p,earth_,c_earth,0.95,41);rained(u,s,p,wet_,0.50,47);
}
