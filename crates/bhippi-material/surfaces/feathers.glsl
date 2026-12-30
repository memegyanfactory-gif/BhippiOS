//! name: Feathers
//! kind: fur
//! about: Feathers that lie over each other, each with its quill and fine barbs, split here and there.
//! size: 0.3
//! deep: 0.004
//! lay: own
//! needs cloth_tools
//! set count 9 4..30 Feathers across a tile
//! set wide 0.26 0.12..0.4 Slim or broad
//! set wild 0.35 0..1.5 In order or ruffled
//! set splits 0.4 0..1 Barbs that have come apart
//! set bars 0.0 0..1 Dark bars across them
//! set rims 0.4 0..1 Pale rims
//! set downy 0.5 0..1 Down at their feet
//! set shine 0.4 0..1 Dull or silky
//! color main #cfc9bf The feathers
//! color tip #e9e5dd Rims and tips
//! color root #9b948a Down below
//! color bar #4a4038 Bars
//! look sheen=0.25
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),4+Z0,.55,3);float way0=-1.571+wild*.8*gn(u,ivec2(3),5);float h=.03;float fine=fbm(u,ivec2(260),2+Z0,.8,7);vec3 col=c_root*(.92+.12*fine);float ro=.9;
 for(int k=0;k<12+Z0;k++){int nn=int(count)+(k%3);ivec2 n=ivec2(nn);vec2 p=(u+vec2(.37,.19)*float(k))*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);
  for(int i=0;i<9+Z0;i++){ivec2 g=ivec2(i%3-1,i/3-1);ivec2 w=wr(c+g,n);vec4 r=r4(w,21+k*9);vec4 e=r4(w,22+k*9);float a=way0+(r.z-.5)*(.25+wild);vec2 d=vec2(cos(a),sin(a));vec2 q=f-vec2(g)-.5-(r.xy-.5)*.75;float L=.62*(.8+.2*r.w);float t=dot(q,d)/L;if(abs(t)>=1.)continue;t=t*.5+.5;
   float v=dot(q,vec2(-d.y,d.x))-(e.x-.5)*.22*(t*t-.3);float ww=wide*(.8+.4*e.y)*pow(sat(sin(3.14159*pow(t*.985,.72))),.55);float x=v/max(ww,1e-4);float ax=abs(x);if(ax>=1.)continue;
   // Barbs run out from the quill, slanting to the tip; some have come apart.
   float side=x<0.?0.:1.;float b=t*2.*L/wide*.62-ax*.55;int who=k*64+(w.x*7+w.y)%64;float sp=n1(b*7.,512,who*2+int(side),31);float ln=n1(b*46.,1024,who*2+int(side),33);float gap=smoothstep(.80-.35*splits*ax,.92,sp)*smoothstep(.15,.6,ax);if(gap>.6)continue;if(ax>.86+.14*ln)continue;
   float down=downy*(1.-smoothstep(.12,.42,t));float quill=exp(-sq(v/.0055));float z=.08+.50*(float(k)*.8+e.w*2.)/11.+.28*t*(1.-.45*t)+.07*(1.-ax*ax)+.05*quill+.012*(ln-.5);if(z<=h)continue;h=z;
   vec3 m=mix(c_main,c_tip,rims*sat(smoothstep(.62,1.,ax)*.8+smoothstep(.80,1.,t)));if(bars>.01)m=mix(m,c_bar,bars*smoothstep(.10,.34,sin(t*19.+e.z*6.+.5*ax*(1.-ax)*4.)+.25*(sp-.5)));m=mix(m,c_root*1.1,down*.7);m*=.86+.24*ln+.20*(e.z-.5);m*=mix(.78,1.04,smoothstep(.12,.62,z))*mix(.84,1.,smoothstep(0.,.5,t));m=mix(m,c_tip*1.02,quill*.6*smoothstep(1.,.7,t));col=m;ro=mix(.82,.46,shine)+.2*down;}}
 s.col=col*(1.+.07*slow);s.h=sat(h);s.rough=ro;s.ao=mix(.84,1.,smoothstep(.06,.5,h));s.spec=.8;
}
