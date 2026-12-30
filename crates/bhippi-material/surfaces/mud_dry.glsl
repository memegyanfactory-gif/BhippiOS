//! name: Dry mud
//! kind: ground
//! about: A dried out pond: plates with raised rims, fine cracks, dust.
//! size: 1.2
//! deep: 0.022
//! set plates 0.5 0..1 How big the plates are
//! set curl 0.45 0..1 How far the rims rise
//! set gap 0.5 0..1 How wide the cracks are
//! set damp 0.0 0..1 Still damp
//! color main #a58d6d The mud
//! color dark #4e3b29 In the cracks
void surface(vec2 u,inout Surf s){
 int n=int(mix(12.,5.,plates));Cel a=cel(bend(u,ivec2(n*3),4,.42,3),ivec2(n),.95,5);Cel b=cel(bend(u,ivec2(n*7),3,.42,7),ivec2(n*4),1.,9);vec4 r=r4(a.id,11);float fine=fbm(u,ivec2(110),4,.72,13);float mid=fbm(u,ivec2(12),5,.6,15);
 float w=mix(.012,.075,gap)*(.55+.9*fb(u,ivec2(4),3,.5,17));float in_=smoothstep(w*.55,w,a.edge);float d=sat((a.edge-w)/.30);float fineC=(1.-smoothstep(.012,.05,b.edge))*smoothstep(.42,.75,fb(u,ivec2(5),3,.5,19))*in_;
 float top=.62+.10*(r.x-.5)+curl*.30*pow(1.-d,3.)*(.5+.8*r.y)+dot(a.to,r.zw-.5)*.10+.035*mid+.018*fine-.12*fineC;float low=.08+.05*fine+.05*mid;
 vec3 col=c_main*(1.+.12*fine+.12*mid+.16*(r.x-.5));col=mix(col,c_dark,.6*fineC);col*=1.+.12*pow(1.-d,3.);col*=1.-.45*damp;
 s.col=mix(c_dark*(1.+.3*fine),col,in_);s.h=mix(low,top,in_);s.rough=mix(.95,mix(.90,.42,damp),in_);s.ao=mix(.3,1.,smoothstep(w*.3,w*1.3,a.edge));
}
