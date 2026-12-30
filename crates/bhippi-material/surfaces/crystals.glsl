//! name: Crystals
//! kind: stones
//! about: A crust of quartz points grown together, six-sided, pale at the root and coloured at the tip, flat faces that flash.
//! size: 0.3
//! deep: 0.022
//! lay: up
//! needs: stone_tools
//! set big 0.5 0..1 Small or big points
//! set tones 0.5 0..1 How different they are
//! color main #5f4778 The tips
//! color root #a79fb0 At the root
//! color deep #2a1d3c Deep inside
//! look scatter=0.45 scatter_color=#a58fd0 coat=1 coat_rough=0.03 coat_bump=1 ior=1.54
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),4,.55,3);vec4 b=f4(u,ivec2(30),4,.6,23);vec4 c=f4(u,ivec2(220),2,.85,41);float h=-9.;vec4 own=vec4(0);float side=0.;float up=0.;
 for(int k=0;k<3;k++){int n=int(mix(13.,6.,big))*(k==0?1:k==1?2:4);vec2 p=u*float(n)+vec2(.37,.71)*float(k);ivec2 i=ivec2(floor(p));vec2 f=p-vec2(i);
  for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);ivec2 w=wr(i+g,ivec2(n));vec4 r=r4(w,31+k);vec4 e=r4(w,41+k);vec2 o=f-vec2(g)-.5-(r.xy-.5)*.8;o=rot(e.x*6.28)*o;float t=(e.y-.5)*.8;o.x-=0.;vec3 d=vec3(o.x,o.x*.5+o.y*.8660254,o.x*.5-o.y*.8660254)*(1.+.35*(e.yzw-.5));vec3 m=abs(d);float l=max(m.x,max(m.y,m.z));float wide=.42+.30*r.w;
   float size=k==0?1.:k==1?.52:.27;float z=-.10+.46*r.z*(k==0?1.:.85)+(.62-l*(1.55+.7*e.w)+t*o.x*.7)*size*.72;if(z>h){h=z;own=vec4(e.zw,r.z,r.w);side=m.x>=l?1.:m.y>=l?2.:3.;side+=(side<1.5?step(0.,d.x):side<2.5?step(0.,d.y):step(0.,d.z))*3.;up=sat(1.-l/wide);}}}}
 vec3 col=mix(c_root,c_main,smoothstep(.15,.85,up+.25*(h-.5)+.2*a.x));col=mix(col,c_deep,.55*smoothstep(.55,.20,h));col*=1.+tones*(.5*(own.x-.5)+.35*(fract(side*.381966+own.y)-.5))+.06*b.x;col=over(col,c_root*1.1,.30*smoothstep(.35,.9,b.y+.5*a.y)*(1.-up));
 s.col=col;s.h=sat(h)+.004*b.z;s.rough=.09+.08*sat(b.w)+.25*smoothstep(.45,.1,h);s.ao=mix(.4,1.,smoothstep(.15,.55,h));
}
