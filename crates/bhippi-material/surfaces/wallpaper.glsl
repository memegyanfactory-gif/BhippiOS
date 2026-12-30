//! name: Wallpaper
//! kind: paper
//! about: Damask flowers or stripes printed and pressed on paper.
//! size: 0.53
//! deep: 0.0004
//! lay: up
//! needs cloth_tools ornament_tools
//! set across_ 1 1..4 Flowers across a tile
//! set stripes 0 0..12 Stripes instead of flowers (0 none)
//! set frame_ 1 0..1 Bows round the flowers
//! set pressed 0.6 0..1 How far the pattern is raised
//! set sheen_ 0.6 0..1 The pattern shines
//! set fibres_ 0.3 0..1 Paper that shows
//! set old 0.15 0..1 Faded and stained
//! color main #6f7f77 The ground
//! color print_ #a3ac9b The pattern
//! color line #c7c3a6 Fine lines
//! color stain #8a7350 Where it is stained
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(2,3),5+Z0,.58,3);float cloud=fbm(u,ivec2(60),4+Z0,.75,5);float fine=fbm(u,ivec2(420),2+Z0,.85,7);float p=0.;float l=0.;float e=-1.;
 if(stripes>.5){float x=fract(u.x*float(int(stripes+.5)));e=(.25-abs(x-.5));p=smoothstep(-.004,.004,e);e*=1.2;l=smoothstep(.006,.003,abs(abs(x-.5)-.285));}
 else{int k=int(across_+.5);vec3 d=damasks_(u+.0007*vec2(gn(u,ivec2(90),9),gn(u,ivec2(90),11)),ivec2(k,max(k*3/4,1)));e=max(d.x,frame_>.5?d.z:-1.);p=smoothstep(-.0012,.0012,e);l=smoothstep(-.0012,.0012,d.y)*p;}
 float thin=sat(.93+.10*cloud+.10*fine);vec3 c=c_main*(1.+.04*slow+.03*cloud);c=mix(c,c_print_*(1.+.05*cloud),p*thin);c=mix(c,c_line,l*thin);c*=1.+.05*fibres_*fine;
 float o=old*smoothstep(-.1,.8,slow+.25*cloud);c=mix(c,vec3(lum(c))*1.12,o*.45);c=mix(c,c*c_stain/max(max(c_stain.r,c_stain.g),c_stain.b),sat(o*.9+old*.25));
 s.col=c;s.h=.35+.42*pressed*smoothstep(-.004,.012,e)-.10*l*pressed+.05*cloud+.05*fine;s.rough=mix(.82,mix(.82,.42,sheen_),p*(1.-l))+.04*cloud+.08*o;
}
