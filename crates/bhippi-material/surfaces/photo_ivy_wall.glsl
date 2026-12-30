//! name: Ivy
//! kind: masonry
//! about: Dark glossy leaves that cover a wall, from a photograph.
//! picture: ivy_wall
//! lay: up
//! needs photo_tools
//! look scatter=.15 scatter_color=#8fb53a
//! set strong 1.0 0.4..1.8 How far its tones lie apart
//! set turned 0.0 0..1 Leaves that turn red in autumn
//! set wet_ 0.0 0..1 Rain on it, then water in the low places
//! set dry_ 0.0 -0.4..0.3 Duller or shinier
//! color main auto Its colour
void surface(vec2 u,inout Surf s){
 Pic p=taken(u,s,c_main,strong,dry_);{float a=sat(turned*1.6-.6+fbm(u,ivec2(7),4,.6,53)*.9);s.col=mix(s.col,lum(s.col)*vec3(3.1,.55,.18),a);}rained(u,s,p,wet_,0.20,47);
}
