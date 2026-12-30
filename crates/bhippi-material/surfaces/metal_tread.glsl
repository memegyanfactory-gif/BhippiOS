//! name: Tread plate
//! kind: metals
//! about: Raised bars set crosswise so that boots do not slip, their tops worn bright.
//! size: 0.32
//! deep: 0.0022
//! set bars 0.0 0..1 One bar (0) or five beside each other (1)
//! set worn 0.6 0..1 Tops rubbed bright by boots
//! set dirt 0.4 0..1 Dirt between the bars
//! color main #a9acaf The metal
//! color dirt #2f2a25 The dirt
void surface(vec2 u,inout Surf s){
 // The end of every bar points at the middle of the next one; the whole lies askew.
 vec2 p=vec2(u.x+u.y,u.x-u.y)*6.;ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c)-.5;float h=0.;
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=c+ivec2(x,y);vec2 q=f-vec2(x,y);vec2 l=((g.x+g.y)%2+2)%2==0?q:vec2(-q.y,q.x);
  float k;if(bars>.5){float b=clamp(floor(l.y/.17+.5),-2.,2.);l.y-=b*.17;k=1.-length(vec2(max(abs(l.x)-.34,0.)/.09,l.y/.058));}else{float t=sat(1.-sq(l.x/.56));k=t<=0.?-1.:1.-abs(l.y)/(.135*pow(t,.60));}
  h=max(h,smoothstep(0.,.72,k));}}
 float fine=fbm(u,ivec2(70),4,.7,5);float mill=gn(u,ivec2(3,190),9);float hair=max(scratch(u,ivec2(12),.95,.010,.7,6.,11),.7*scratch(u+.3,ivec2(22),.9,.016,.2,6.,13));
 float low=1.-h;float grime=dirt*low*smoothstep(-.35,.7,fbm(u,ivec2(7),5,.6,21)+.9*smoothstep(.0,.35,h)*low);
 s.h=.12+.78*h+.018*fine+.01*mill-.03*hair;s.metal=1.-sat(grime*1.1);
 s.col=mix(c_main*(1.+.05*mill),c_dirt,sat(grime));
 s.rough=mix(.44+.05*fine,mix(.44,.20,worn),smoothstep(.75,1.,h))+.10*hair;s.rough=mix(s.rough,.92,sat(grime));
}
