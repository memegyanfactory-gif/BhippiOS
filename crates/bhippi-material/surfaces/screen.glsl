//! name: Screen
//! kind: effects
//! about: A wall of light: every dot three little lamps, and a picture that runs over them.
//! size: 0.36
//! deep: 0.0012
//! set count 0.35 0..1 How fine the dots are
//! set picture 0.4 0..1 Waves of colour, bars, or one colour
//! set round_ 0.5 0..1 Round or square lamps
//! set gap 0.3 0..1 Dark between them
//! set single 0.0 0..1 One lamp for each dot, in its own colour
//! color main #2a6bff First colour
//! color second #ff2a6b Second colour
//! color off_ #08090b What is dark
//! look glow=1.4 coat=0.4 coat_rough=0.25
void surface(vec2 u,inout Surf s){
 int n=int(mix(16.,96.,count));vec2 p=u*float(n);ivec2 id=ivec2(floor(p));vec2 f=p-vec2(id);vec2 at=(vec2(id)+.5)/float(n);
 float a=.5+.5*fbm(at,ivec2(2),4,.55,3);float b=.5+.5*sin(6.2831853*(at.y*3.+.6*gn(at,ivec2(3),5)));vec3 c=mix(c_main,c_second,smoothstep(.2,.8,a))*(.15+1.1*b*b);if(picture>.66)c=c_main;else if(picture>.33){float col_=float(id.x*12/n);float hi=r1(ivec2(int(col_),1),7);c=mix(c_main,c_second,at.y)*step(at.y,.15+.75*hi)*step(.12,fract(at.x*12.))*1.1;}
 float x=single>.5?f.x:f.x*3.;int k=int(x);vec2 q=single>.5?(f-.5)*1.06:vec2(fract(x)-.5,(f.y-.5)*1.15);float d=mix(max(abs(q.x)*1.1,abs(q.y)*.92),length(q*vec2(1.,.8)),round_);float lamp=1.-smoothstep(mix(.50,.30,gap),mix(.56,.38,gap),d);vec3 only=single>.5?vec3(.42):k==0?vec3(1,0,0):k==1?vec3(0,1,0):vec3(0,0,1);
 vec3 l=c*only*2.6*lamp;s.col=max(l,c_off_);s.glow=lamp*step(.004,lum(c));s.h=.4+.5*lamp;s.rough=mix(.75,.25,lamp);
}
