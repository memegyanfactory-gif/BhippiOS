//! name: Obsidian
//! kind: stones
//! about: Glass of a volcano, or flint: broken like glass in shells with fine ribs and sharp ridges between them.
//! size: 0.5
//! deep: 0.035
//! needs: stone_tools
//! set shells 0.5 0..1 Many small or few big breaks
//! set ribs 0.5 0..1 Ribs in the shells
//! set flakes 0.0 0..1 White snowflakes in it
//! set bands 0.25 0..1 Bands of another tone
//! color main #131315 The glass
//! color second #2c2523 The bands
//! color flakes #8f8f8c The snowflakes
//! look coat=1 coat_rough=0.03 coat_bump=1 ior=1.5
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(2),4,.5,3);vec4 b=f4(u,ivec2(20),4,.55,23);int n=int(mix(7.,3.,shells));float h=9.;vec2 to=vec2(0);vec4 own=vec4(0);float second_=9.;
 for(int k=0;k<2;k++){ivec2 m=ivec2(k==0?n:n*2);vec2 p=(u+.02*a.xy)*vec2(m);ivec2 i=ivec2(floor(p));vec2 f=p-vec2(i);for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);ivec2 w=wr(i+g,m);vec4 r=r4(w,31+k);vec2 o=f-vec2(g)-.5-(r.xy-.5)*.9;float z=(k==0?.12+.34*r.z+.55*dot(o,o):.40+.46*r.z+.60*dot(o*vec2(1.,1.7),o)+.30*dot(o,r.wx-.5));if(k==1&&r.w>.7)continue;if(z<h){second_=h;h=z;to=o;own=vec4(r.zw,float(k),r.x);}else second_=min(second_,z);}}}
 float l=length(to);float rib=sin(l*(own.z<.5?46.:30.)+4.*b.x+own.x*9.)*smoothstep(.12,.55,l)*(.5+.5*b.y);float ridge_=1.-smoothstep(.0,.035,second_-h);
 float band=bands*smoothstep(-.1,.7,gn(vec2(u.x+.3*a.x,u.y+.10*a.y),ivec2(1,7),51)+.3*b.z);vec3 col=mix(c_main,c_second,band);
 float flake=0.;if(flakes>.01){vec2 p=(u+.010*b.xy)*13.;ivec2 i=ivec2(floor(p));vec2 f=p-vec2(i);for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec4 r=r4(wr(i+g,ivec2(13)),61);if(r.z<.75*flakes){float d=length(f-vec2(g)-.5-(r.xy-.5)*.6)/(.16+.32*r.w);flake=max(flake,(1.-smoothstep(.35,1.,d+.35*b.w))*(.45+.55*smoothstep(-.2,.5,b.z+b.w)));}}}col=over(col,c_flakes,.85*flake);}
 col=over(col,col*2.2+.012,.55*ridge_);s.col=col;s.h=sat(h)+ribs*.011*rib;s.rough=.07+.05*sat(b.y)+.30*flake+.12*ridge_;s.spec=1.-.4*flake;
}
