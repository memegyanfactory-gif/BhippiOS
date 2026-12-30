//! name: Gravel
//! kind: ground
//! about: Loose stones of every size heaped over each other, grey, brown, violet and white, with grit and sand between them.
//! size: 0.8
//! deep: 0.026
//! lay: up
//! needs: stone_tools
//! set big 0.45 0..1 How big the stones are
//! set round_ 0.7 0..1 Broken (0) or river worn (1)
//! set sand 0.35 0..1 Sand between them
//! set tones 0.6 0..1 How different they are
//! set dusty 0.25 0..1 Dust of the sand on them
//! color main #7f7a72 Most of the stones
//! color second #8b7459 Brown stones
//! color third #524f51 Dark stones
//! color fourth #a9a398 Pale stones
//! color sand #7d6b52 The sand
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(4),4,.55,3);vec4 b=f4(u,ivec2(26),5,.66,23);vec4 c=f4(u,ivec2(190),2,.85,41);
 float best=.10+.13*sand+.035*a.x+.03*b.x+.035*c.x;vec3 col=c_sand*(1.+.16*c.y+.12*b.y)*(1.+.3*(sat(c.z-.3)-sat(-c.z-.3)));float ro=.95;
 for(int k=0;k<5;k++){int n=int((k==0?7.:k==1?10.:k==2?15.:k==3?25.:43.)*mix(1.7,.75,big));vec2 p=(u+.0022*b.xy)*float(n)+vec2(.37,.71)*float(k);ivec2 i=ivec2(floor(p));vec2 f=p-vec2(i);
  for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);uint z=hv(wr(i+g,ivec2(n)),11+k*13);vec4 r=b4(z)*.5+.5;vec4 e=b4(hu(z+1u))*.5+.5;vec4 m=b4(hu(z+7u))*.5+.5;if(r.w<.12+.42*sand*(k==0?.6:1.))continue;
   float w=e.x*6.2832;vec2 d=vec2(cos(w),sin(w));vec2 o=f-vec2(g)-.5-(r.xy-.5)*.75;float wide=.60*(.62+.38*e.y);vec2 q=vec2(dot(o,d),dot(o,vec2(-d.y,d.x))*(1.12+.55*e.z))/wide;q+=.10*vec2(q.y*q.y,-q.x*q.x)*(m.x*2.-1.);
   float l=length(q);float five=max(max(q.x*(.92+.4*m.x),dot(q,vec2(.309,.951))*(.85+.4*m.y)),max(dot(q,vec2(-.809,.588))*(.90+.4*m.z),max(dot(q,vec2(-.809,-.588))*(.85+.4*m.w),dot(q,vec2(.309,-.951))*(.92+.4*e.w))));l=mix(max(five*1.04,l*.80),l,round_);if(l>=1.)continue;
   float dome=mix(min((1.-l)*1.9,.62+.30*dot(q,m.xy-.5)),pow(1.-l*l,.55),round_);float z_=.09+.46*r.z*(k<2?1.:.82)+dome*wide*(.12+4.6/float(n))+.012*b.z;
   if(z_>best){best=z_;float t=m.z;vec3 st=t<.42?c_main:t<.66?mix(c_main,c_second,tones):t<.86?mix(c_main,c_third,tones):mix(c_main,c_fourth,tones);st*=1.+tones*.55*(m.w-.5);st*=mix(vec3(1),e.w<.33?vec3(1.07,.96,1.02):e.w<.66?vec3(1.08,1.,.88):vec3(.93,1.,1.05),tones);
    float vein=abs(dot(q,vec2(.6,.8))+.16*b.w-(e.z-.5));st=over(st,c_fourth*1.15,step(.86,e.w)*(1.-smoothstep(.02,.07,vein))*.8);st*=1.+.09*b.y+.13*c.y+.18*(sat(c.w-.35)-sat(-c.w-.35));st=over(st,c_sand,dusty*(.25+.75*smoothstep(.55,1.,l))*(.8+.4*b.w));st*=mix(.55,1.,smoothstep(1.,.70,l));col=st;ro=mix(.92,.74,round_)+.05*c.x+.06*dusty;}}}}
 s.col=col;s.h=sat(best);s.rough=ro;s.ao=mix(.55,1.,smoothstep(.12,.48,best));s.spec=.9;
}
