//! name: Gravel
//! kind: ground
//! about: Loose stones of every size heaped over each other.
//! size: 0.8
//! deep: 0.024
//! set big 0.45 0..1 How big the stones are
//! set round_ 0.6 0..1 Broken (0) or river worn (1)
//! set sand 0.35 0..1 Sand between them
//! set tones 0.6 0..1 How different they are
//! color main #8b857b Grey stones
//! color second #a38a6c Brown stones
//! color third #5d5c5e Dark stones
//! color sand #8c7657 The sand
void surface(vec2 u,inout Surf s){
 float fine=fbm(u,ivec2(120),4,.75,3);float mid=fbm(u,ivec2(9),5,.6,5);float best=.10+.10*sand+.05*mid+.02*fine;vec3 col=c_sand*(1.+.35*fine+.15*mid);float ro=.95;float hit=0.;
 for(int k=0;k<4;k++){int n=int((k==0?7.:k==1?11.:k==2?18.:31.)*mix(1.7,.75,big));vec2 p=u*float(n)+vec2(.37,.71)*float(k);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);
  for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);ivec2 w=wr(c+g,ivec2(n));vec4 r=r4(w,11+k*13);vec4 e=r4(w,12+k*13);if(r.w<.16+.35*sand*float(k==0?0:1))continue;vec2 q=rot(e.x*6.28)*(f-vec2(g)-.5-(r.xy-.5)*.7);float wide=.62*(.65+.35*e.y);q/=wide*vec2(1.,.66+.3*e.z);
   float a=atan(q.y,q.x);float shape=1.+.07*sin(a*2.+e.w*6.)+.05*sin(a*3.+e.y*9.)+(1.-round_)*.06*sin(a*5.+e.z*20.);float d=length(q)/shape;if(d<1.){float dome=pow(1.-d*d,mix(.38,.62,round_));vec3 fa=vec3(r.xy-.5,0.);float facet=(1.-round_)*(.16*abs(fract(dot(q,rot(e.w*6.)[0])*1.3)-.5)+.14*dot(q,fa.xy*2.));
    float z=(.10+.50*r.z*(k<2?1.:.75))+dome*wide*.72*(float(7)/float(n)*mix(1.7,.75,big)+.10)+facet*.25;if(z>best){best=z;hit=1.;float t=r1(w,15+k);vec3 st=t<.45?c_main:t<.75?mix(c_main,c_second,tones):mix(c_main,c_third,tones);st*=.72+.60*mix(.5,r1(w,16+k),tones);st*=1.+.16*fine+.08*sin(dot(q,vec2(3.,7.))+e.w*9.)*step(.7,e.w);st*=mix(.55,1.,smoothstep(1.02,.80,d));col=st;ro=mix(.88,.66,round_)+.06*fine;}}}}}
 s.col=col;s.h=sat(best);s.rough=ro;s.ao=mix(.62,1.,smoothstep(.12,.45,best));
}
