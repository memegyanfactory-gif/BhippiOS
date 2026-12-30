//! name: Printed laminate
//! kind: composites
//! about: Circuit board: green lacquer over copper tracks, solder dots, white print.
//! size: 0.08
//! deep: 0.00018
//! set count 0.5 0..1 How many tracks
//! set parts 0.5 0..1 Rows of solder dots
//! color main #0d4a2a The lacquer
//! color track #2c7a45 Tracks under it
//! color metal_ #d9c07a Gold and solder
//! color print #dfe6df White print
//! look coat=0.8 coat_rough=0.12 coat_bump=0.5
void surface(vec2 u,inout Surf s){
 int n=int(mix(24.,64.,count)*.5+.5)*2;vec2 p=u*float(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c)-.5;float line=9.;
 // Tracks run straight or at 45 degrees from cell to cell; blocks of them share one way.
 for(int k=0;k<2;k++){ivec2 N=ivec2(n);int bl=k==0?4:8;ivec2 b=ivec2(floor(vec2(c)/float(bl)));vec4 r=r4(wr(b,N/bl),3+k*5);int way=int(r.x*4.);vec2 q=way==0?f:way==1?f.yx:way==2?rot(.7853982)*f*1.0:rot(-.7853982)*f;float d=abs(way>1?fract(q.y*.7071+.5)-.5:q.y);vec4 e=r4(wr(c,N),7+k);if(r.y<.75&&(k==0||r.z<.4))line=min(line,d+step(.93,e.x)*0.);}
 float track=1.-smoothstep(.16,.21,line);vec4 z=r4(wr(c,ivec2(n)),17);float l=length(f);float via=step(z.x,.05);float ring=via*(1.-smoothstep(.36,.42,l));float hole=via*(1.-smoothstep(.12,.17,l));
 ivec2 bn=ivec2(n/8);ivec2 bk=ivec2(floor(p/8.));vec4 g=r4(wr(bk,bn),21);vec2 q=p-vec2(bk)*8.;float pad=0.;float body=0.;float ink=0.;
 if(g.x<parts*.55){vec2 o=q-4.;if(g.y>.5)o=o.yx;float in_=step(abs(o.x),3.3)*step(abs(o.y),2.9);float t=abs(fract(o.x*1.5)-.5)/1.5;pad=(1.-smoothstep(.13,.17,t))*step(1.75,abs(o.y))*step(abs(o.y),2.65)*step(abs(o.x),2.9);body=step(max(abs(o.x)-2.9,abs(o.y)-1.45),0.);float fr=max(abs(o.x)-3.2,abs(o.y)-2.85);ink=1.-smoothstep(.05,.10,abs(fr));track*=1.-in_*.9;ring*=1.-in_;hole*=1.-in_;}
 float weave_=.5+.5*sin(p.x*6.2831853*1.)*sin(p.y*6.2831853*1.);float slow=fbm(u,ivec2(3),4,.6,25);float metal_a=max(pad,ring*(1.-hole));
 vec3 col=mix(c_main*(1.+.06*weave_+.10*slow),c_track,track);col=mix(col,c_print,sat(ink));col=mix(col,vec3(.022,.023,.025),body);col=mix(col,c_metal_,metal_a);col=mix(col,vec3(.01),hole);
 s.col=col;s.metal=metal_a;s.h=.35+.12*track+.10*ring+.16*pad-.35*hole+.50*body+.03*weave_*(1.-body);s.rough=mix(.38,.24,metal_a)+.25*body;s.spec=mix(1.,.35,body);
}
