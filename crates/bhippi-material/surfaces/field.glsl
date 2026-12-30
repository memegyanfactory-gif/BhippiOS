//! name: Force field
//! kind: effects
//! about: Hexagons of light in the air: bright rims, a few cells lit up. You see through it.
//! size: 0.30
//! deep: 0.0005
//! set count 0.35 0..1 How fine
//! set rim_ 0.35 0..1 How wide the lines are
//! set lit 0.3 0..1 How many cells are lit up
//! color main #38c8ff The light
//! look glow=1.6 glass=1 thin=1 ior=1.1 glass_depth=1
void surface(vec2 u,inout Surf s){
 float n=floor(mix(4.,16.,count)+.5);vec2 p=u*vec2(n*2.,floor(n*1.1547*.5+.5)*2.)*vec2(.5,1.);p.x*=1.;vec2 g=vec2(1.,1.);vec2 a=fract(p)-.5;vec2 b=fract(p+.5)-.5;vec2 k=vec2(1.,1./1.1547*1.5);vec2 a1=a*vec2(1.,1.7320508);vec2 b1=b*vec2(1.,1.7320508);bool first=dot(a1,a1)<dot(b1,b1);vec2 q=first?a1:b1;ivec2 id=first?ivec2(floor(p)):ivec2(floor(p+.5))+ivec2(977,131);q=abs(q);float d=.5-max(q.x,dot(q,vec2(.5,.8660254)));
 vec4 r=r4(ivec2(((id.x%int(n))+int(n))%int(n)+(first?0:500),((id.y%int(floor(n*1.1547*.5+.5)*2.))+int(floor(n*1.1547*.5+.5)*2.))%int(floor(n*1.1547*.5+.5)*2.)),3);float w=mix(.012,.07,rim_);float line_=1.-smoothstep(w*.4,w,d);float halo=exp(-d*16.)*.22;float on=step(1.-lit,r.x)*(.05+.30*r.y)*(.5+1.*d);
 float e=max(line_,max(halo,on));s.col=mix(vec3(.96),c_main*(1.+.9*line_),sat(e*2.2));s.glow=e*e*.55;s.h=.5+.3*line_;s.rough=.05;
}
