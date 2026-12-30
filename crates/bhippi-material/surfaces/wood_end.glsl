//! name: End of a log
//! kind: woods
//! about: Rings from the heart outwards, cracks from drying, marks of the saw, bark round it.
//! size: 0.5
//! deep: 0.003
//! lay: own
//! set rings 0.5 0..1 How many years
//! set cracks_ 0.6 0..1 Cracks from drying
//! set saw 0.4 0..1 Marks of the saw
//! set dark_heart 0.5 0..1 Darker in the middle
//! color light #c9a273 Young wood
//! color dark #7d5230 Old wood and rings
//! color bark #3a2a20 Bark
void surface(vec2 u,inout Surf s){
 vec2 p=(fract(u)-.5)*2.;p+=vec2(.06,-.04);float a=atan(p.y,p.x);float wob=.055*gn(vec2(a/6.2831853,.3),ivec2(5,3),3)+.02*gn(vec2(a/6.2831853,.6),ivec2(17,3),5);float l=length(p)*(1.+wob);float R=.90;
 float n=mix(24.,70.,rings);float t=pow(l/R,.85)*n+.55*gn(vec2(a/6.2831853,l),ivec2(9,6),7);float r=fract(t);float mine=r1(ivec2(int(floor(t)),1),9);float ring=sq(r)*(1.-smoothstep(.86,1.,r))*(.35+.85*mine);
 float ray=gn(vec2(a/6.2831853,l),ivec2(260,4),11);float saw_=saw*gn(rot(.5)*u,ivec2(2,150),13);float fine=fbm(u,ivec2(120),3,.8,15);
 float crack=0.;for(int k=0;k<7;k++){vec4 z=r4(ivec2(k,2),17);if(z.w>cracks_)continue;float d=a-(z.x*6.2831853-3.14159)+.10*gn(vec2(l,z.y),ivec2(5,3),19);d=abs(mod(d+3.14159,6.2831853)-3.14159);float from=z.y*.35;float w=.022*z.z*smoothstep(from,R,l)*(1.-.4*step(.6,z.z));crack=max(crack,(1.-smoothstep(w*.5,w+.003,d*l))*step(from,l));}
 float heart=dark_heart*(1.-smoothstep(.38,.62,l+.03*gn(u,ivec2(9),21)));float k=sat(.10+.62*ring+.45*heart+.10*ray+.05*fine);vec3 col=mix(c_light,c_dark,k);col*=1.+.05*saw_+.06*fine-.10*smoothstep(.7,R,l);
 float bark_=smoothstep(R-.015,R+.005,l);float bk=fbm(vec2(a/6.2831853,l),ivec2(60,9),4,.7,23);col=mix(col,c_bark*(1.+.5*bk),bark_);col=mix(col,c_dark*.16,crack*(1.-bark_));
 s.col=col;s.h=mix(.55+.06*(ring-.3)+.07*saw_+.03*fine-.5*crack,.62+.30*bk-.25*smoothstep(R+.06,R+.10,l),bark_);s.rough=mix(.78+.05*fine,.92,bark_);s.ao=1.-.6*crack;s.alpha=1.-smoothstep(R+.085,R+.10,l+.02*bk);
}
