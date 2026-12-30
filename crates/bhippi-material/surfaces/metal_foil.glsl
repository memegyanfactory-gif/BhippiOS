//! name: Crumpled foil
//! kind: metals
//! about: Thin foil that was crumpled and smoothed again: hundreds of small flat mirrors with sharp folds.
//! size: 0.3
//! deep: 0.0075
//! set crumpled 0.6 0..1 How far it was crumpled
//! set polish 0.8 0..1 Matt or bright side
//! color main #e8eaeb The foil
// Small flat faces that lean each its own way and meet in a fold, without a step.
float facets(vec2 u,ivec2 n,float k,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);float t=0.;float w=0.;
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec4 r=r4(wr(c+g,n),s);vec2 q=f-vec2(g)-.5-(r.xy-.5)*.95;float a=exp(-k*dot(q,q));vec2 d=r2(wr(c+g,n),s+1)-.5;t+=a*(dot(q,d)*1.7+(r.z-.5)*.55);w+=a;}}
 return t/w;}
void surface(vec2 u,inout Surf s){
 vec2 q=bend(u,ivec2(4),3,.8,3);vec2 q2=bend(u,ivec2(9),2,.7,7);
 float h=facets(q,ivec2(5),13.,5)*.50+facets(q2,ivec2(12),13.,9)*.27+facets(q2+.13,ivec2(27),12.,11)*.13+facets(u,ivec2(58),11.,13)*.06;
 float fine=fbm(u,ivec2(80),3,.7,19);float line=.02*gn(u,ivec2(2,330),21);
 s.metal=1.;s.col=c_main*(1.+.02*fine);s.h=sat(.5+h*crumpled*1.25)+.003*fine;s.rough=mix(.42,.07,polish)+.025*fine+line+.03*crumpled;
}
