//! name: Obsidian
//! kind: stones
//! about: Glass of a volcano, or flint: broken in hollow shells, with rings that run out from where each was struck and sharp ridges between them.
//! size: 0.5
//! deep: 0.05
//! needs: stone_tools
//! set shells 0.5 0..1 Many small or few big breaks
//! set ribs 0.5 0..1 Rings in the shells
//! set flakes 0.0 0..1 White snowflakes in it
//! set bands 0.25 0..1 Bands of another tone
//! color main #121213 The glass
//! color second #2a2321 The bands
//! color flakes #8f8f8c The snowflakes
//! look coat=0.6 coat_rough=0.03 coat_bump=1 ior=1.5
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),4,.5,3);vec4 b=f4(u,ivec2(20),4,.55,23);int n=int(mix(8.,3.,shells));float h=9.;vec2 to=vec2(0);vec4 own=vec4(0);float next_=9.;
 for(int k=0;k<2;k++){ivec2 m=ivec2(k==0?n:n*3);vec2 p=(u+.030*a.xy)*vec2(m);ivec2 i=ivec2(floor(p));vec2 f=p-vec2(i);for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);ivec2 w=wr(i+g,m);vec4 r=r4(w,31+k);vec4 e=r4(w,41+k);if(k==1&&e.x>.55)continue;vec2 o=rot(e.y*6.28)*(f-vec2(g)-.5-(r.xy-.5)*.9);
   // A hollow, longer than broad, deeper towards one end.
   vec2 q=o*vec2(.75+.3*e.z,1.15+.5*e.w);float l2=dot(q,q);float z=(k==0?.05+.40*r.z+.95*l2+.22*o.x:.26+.62*r.z+.55*l2+.12*o.x);if(z<h){next_=h;h=z;to=o;own=vec4(r.zw,float(k),e.z);}else next_=min(next_,z);}}}
 float l=length(to-vec2(-.55,0.));float ring=sin(l*(own.z<.5?52.:34.)*(1.+.5*own.w)+2.2*b.x+own.x*9.);float fade=smoothstep(1.3,.45,l)*(.45+.55*sat(.5+b.y));float ray=gn(vec2(atan(to.y,to.x+.55)/6.2831853,own.x),ivec2(90,3),55)*smoothstep(.55,1.1,l);float ridge_=1.-smoothstep(.0,.030,next_-h);
 float band=bands*smoothstep(-.1,.7,gn(vec2(u.x+.3*a.x,u.y+.10*a.y),ivec2(1,7),51)+.3*b.z);vec3 col=mix(c_main,c_second,band);
 float flake=0.;if(flakes>.01){vec2 p=(u+.012*b.xy)*17.;ivec2 i=ivec2(floor(p));vec2 f=p-vec2(i);for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec4 r=r4(wr(i+g,ivec2(17)),61);if(r.z<.7*flakes){vec2 o=f-vec2(g)-.5-(r.xy-.5)*.7;float w=atan(o.y,o.x);float d=length(o)/((.12+.30*r.w*r.w)*(1.+.22*sin(w*5.+r.x*9.)+.16*sin(w*11.+r.y*9.)));flake=max(flake,(1.-smoothstep(.45,1.,d))*(.60+.40*sin(d*9.)));}}}col=over(col,c_flakes,.80*flake);}
 col=over(col,col*2.6+.014,.55*ridge_);s.col=col;s.h=sat(h*.8)+ribs*(.0075*ring*fade+.0035*ray);s.rough=.06+.05*sat(b.y)+.25*flake+.12*ridge_;s.spec=1.-.4*flake;
}
