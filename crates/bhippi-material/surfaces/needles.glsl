//! name: Needles
//! kind: ground
//! about: The floor of a pine wood: fallen needles in pairs, one over the other, twigs, crumbs of bark, dark earth below.
//! size: 0.5
//! deep: 0.018
//! lay: up
//! needs: stone_tools
//! set much 0.85 0..1 How many needles
//! set long_ 0.5 0..1 Spruce or pine
//! set twigs 0.4 0..1 Twigs and bark
//! set fresh 0.08 0..1 Green ones among them
//! color main #7a614b The needles
//! color second #9c8468 Paler ones
//! color dark #4d3d31 Old ones
//! color fresh #55603c Green ones
//! color ground #372d25 The earth
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),4,.55,3);vec4 b=f4(u,ivec2(40),4,.68,23);vec4 c=f4(u,ivec2(230),2,.9,41);float h=.10+.05*b.x+.04*a.x+.02*c.x;vec3 col=c_ground*(1.+.35*b.y+.25*c.y);float ro=.95;
 // Crumbs of bark and earth.
 Cel q=cell(u+.004*b.xy,ivec2(48),1.,13);vec4 k=r4(q.id,14);float bit=smoothstep(.02,.12,q.edge-.10*k.y)*step(k.x,.20+.5*twigs);if(bit>0.){col=mix(col,mix(c_dark,c_main,k.z)*(.75+.5*k.w)*(1.+.2*b.w),bit*.9);h+=bit*(.06+.08*k.z);}
 float thin_=smoothstep(.2,1.1,a.y+.3*b.z)*.7;
 for(int i=0;i<22;i++){int n=i<7?8:i<14?11:14;float up=float(i)/22.;float L=mix(.70,1.45,long_)*(i<14?1.:1.1);vec2 p=(u+vec2(.618,.382)*float(i)+.0010*b.zw)*float(n);ivec2 g0=ivec2(floor(p));vec2 f=p-vec2(g0);
  for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);uint z=hv(wr(g0+g,ivec2(n)),201+i*7);vec4 r=b4(z);vec4 e=b4(hu(z+1u));if(e.w*.5+.5>much-thin_*.6)continue;float w=r.z*3.1416;vec2 d=vec2(cos(w),sin(w));vec2 o=f-vec2(g)-.5-.45*r.xy;float l=L*(.70+.30*r.w);float t=dot(o,d)/l+.5;if(t<=0.||t>=1.)continue;float m=t-.5;float v=dot(o,vec2(-d.y,d.x))-.22*e.x*m*m*l;
   bool pair=e.y>-.5;if(pair)v=abs(v)-t*.035*l*(.6+.5*e.z);float wide=.0105*float(n)/8.*(1.-.65*smoothstep(.75,1.,t));float side=v/wide;if(abs(side)>=1.)continue;float z_=.16+.62*up+.10*(e.z*.5+.5)+.10*m*e.x+.030*(1.-side*side);
   if(z_>h){h=z_;float tone=e.y*.5+.5;vec3 q_=tone<.5?c_main:tone<.78?c_second:c_dark;q_=mix(q_,c_fresh,step(r.w*.5+.5,fresh)*step(.4,up));q_*=(.80+.45*up)*(1.+.26*e.z)*(1.+.12*b.w)*(1.-.28*side*side);q_=mix(q_,q_*vec3(1.14,1.,.82),sat(r.x*.5+.5)*.6);q_*=mix(1.,.62,smoothstep(.10,.0,t));col=q_;ro=.62+.10*r.y;}}}}
 if(twigs>.01){for(int i=0;i<2;i++){vec4 w=strand(u+vec2(.23,.57)*float(i)+.0022*b.xy,ivec2(3+i),1.15,.018-.004*float(i),.3,6.28,.7,91+i*5);if(w.x>0.&&w.w<.55*twigs){float z_=.55+.30*w.x-.22*w.z*w.z;if(z_>h){h=z_;col=mix(c_dark,c_second,.35+.3*w.w)*(.80+.25*b.y+.25*c.z)*(1.-.35*abs(w.z));ro=.88;}}}}
 s.col=col;s.h=sat(h);s.rough=ro;s.ao=mix(.42,1.,smoothstep(.10,.55,h));s.spec=.7;
}
