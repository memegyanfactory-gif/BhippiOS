//! name: Crystals
//! kind: stones
//! about: A crust of quartz points grown into each other, six faces to a point, dark in the depth, flashing at the tips.
//! size: 0.3
//! deep: 0.012
//! lay: up
//! needs: stone_tools
//! set big 0.5 0..1 Small or big points
//! set tones 0.5 0..1 How different the faces are
//! set milk 0.3 0..1 Clear or milky
//! color main #5a3f7a The points
//! color root #a99dba Milky places and edges
//! color deep #1b1128 In the depth
//! look scatter=0.35 scatter_color=#a58fd0 ior=1.55
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),4,.55,3);vec4 b=f4(u,ivec2(30),4,.6,23);vec4 c=f4(u,ivec2(220),2,.85,41);int n=int(mix(26.,11.,big));float h=-9.;vec4 own=vec4(0);float side=0.;float near_=9.;float high=0.;
 for(int k=0;k<2;k++){int m=k==0?n:n*2;float size=k==0?1.:.5;vec2 p=u*float(m)+vec2(.37,.71)*float(k);ivec2 i=ivec2(floor(p));vec2 f=p-vec2(i);
  for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);ivec2 w=wr(i+g,ivec2(m));vec4 r=r4(w,31+k);vec4 e=r4(w,41+k);vec2 o=f-vec2(g)-.5-(r.xy-.5)*.9;vec2 q=rot(e.x*6.2831)*o;vec3 d=vec3(q.x,q.x*.5+q.y*.8660254,q.x*.5-q.y*.8660254);
   // Three broad faces and three narrow ones between them, as quartz has.
   float N=.86+.30*e.y;vec3 A=vec3(d.x,-d.y,-d.z);vec3 B=vec3(-d.x,d.y,d.z)*N;float l1=max(A.x,max(A.y,A.z));float l2=max(B.x,max(B.y,B.z));float l=max(l1,l2);float z=(.62*r.z-l*(1.30+.55*r.w)+dot(o,e.zw-.5)*1.1)*size-(k==1?.16:0.);
   if(z>h){h=z;own=vec4(e.zw,r.z,r.w);side=l1>=l2?(A.x>=l1?1.:A.y>=l1?2.:3.):(B.x>=l2?4.:B.y>=l2?5.:6.);vec3 M=max(A,B);float mid=max(min(M.x,M.y),min(max(M.x,M.y),M.z));near_=min(l-mid,1.)/size;high=sat(1.-l*1.6);}}}}
 float t=sat((h+.34)/.80);float face=fract(side*.381966+own.y*7.);vec3 col=mix(c_deep,c_main,smoothstep(.05,.85,t));col*=mix(1.,mix(.40,1.95,face*face),tones);col*=mix(vec3(1),vec3(1.10,1.,1.12),tones*(own.x-.5));
 float cloud=milk*smoothstep(-.1,.9,b.x+.6*a.y+.5*(own.z-.5));col=over(col,c_root,.65*cloud*(1.-.7*high));col=over(col,c_root*1.1,.40*(1.-smoothstep(.0,.045,near_))*t);col*=1.+.05*b.y+.04*c.y;
 s.col=col;s.h=sat(.46+h*uSize/(float(n)*.018));s.rough=.05+.06*sat(b.w)+.30*cloud*(1.-high)+.25*smoothstep(.25,.0,t);s.ao=mix(.35,1.,smoothstep(.0,.55,t));
}
