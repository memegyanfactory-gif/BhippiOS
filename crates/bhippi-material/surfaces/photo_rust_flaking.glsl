//! name: Flaking rust
//! kind: metals
//! about: Old steel eaten by rust that comes off in scales, from a photograph.
//! picture: rust_flaking
//! needs photo_tools
//! set strong 1.0 0.4..1.8 How far its tones lie apart
//! set wet_ 0.0 0..1 Rain on it, then water in the low places
//! set dry_ 0.0 -0.4..0.3 Duller or shinier
//! color main auto Its colour
void surface(vec2 u,inout Surf s){
 Pic p=taken(u,s,c_main,strong,dry_);rained(u,s,p,wet_,0.55,47);
}
