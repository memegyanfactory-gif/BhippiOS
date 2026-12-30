//! name: Lichen
//! kind: wear
//! about: Crusts of lichen: rosettes with a pale rim that grow into each other, small dots within. Made to lie on stone, roofs and bark.
//! size: 0.6
//! deep: 0.0016
//! needs: stone_tools
//! set much 0.5 0..1 How much of it there is
//! set mixed 0.4 0..1 How much of the second kind
//! color main #989c86 The pale kind
//! color second #a8823c The orange kind
//! color dark #55584a Its middle
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),4,.55,3);vec4 b=f4(u,ivec2(26),5,.70,23);vec4 c=f4(u,ivec2(170),2,.85,41);float al=0.;float h=0.;vec3 col=c_main;
 for(int k=0;k<3;k++){ivec2 n=ivec2(k==0?5:k==1?12:29);vec2 p=(u+(.010/float(k+1))*b.xy)*vec2(n);ivec2 i=ivec2(floor(p));vec2 f=p-vec2(i);
  for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);ivec2 w=wr(i+g,n);vec4 r=r4(w,31+k);if(r.z<.18+.62*much+.30*a.x){float R=.52*mix(.28,1.,r.w*r.w);float d=length(vec2(g)+.5+(r.xy-.5)*(1.-R)-f)/R+.20*b.z+.05*c.x;float t=1.-smoothstep(.90,1.,d);
   if(t>al*.5&&t>.01){vec4 e=r4(w,41+k);float rim=smoothstep(.45,.90,d);float dots=smoothstep(.45,1.1,c.y+.6*b.w)*(1.-rim);vec3 q=(e.x<mixed*.8?c_second:c_main)*(.80+.36*e.y);q=mix(mix(q,c_dark,.45*(1.-smoothstep(.1,.7,d))),q*1.14,rim);q*=1.+.18*c.z+.14*b.w;q=mix(q,c_dark*.8,.55*dots);col=q;al=max(al,t);h=.35+.40*rim+.22*c.x+.25*dots;}}}}}
 s.col=col;s.h=h;s.rough=.94;s.alpha=al;s.spec=.6;
}
