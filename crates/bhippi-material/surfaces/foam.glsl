//! name: Foam
//! kind: plastics
//! about: Open cells of a sponge, closed beads of polystyrene, or the skin of a soft foam.
//! size: 0.06
//! deep: 0.0024
//! set kind_ 0 0..1 Sponge with open cells (0) or beads (1)
//! set count 0.45 0..1 How fine
//! set holes 0.5 0..1 Large holes in it
//! set tones 0.3 0..1 How uneven its colour is
//! color main #d9b545 The foam
//! color deep #7a5a18 In the holes
void surface(vec2 u,inout Surf s){
 int n=int(mix(14.,46.,count)+.5);float slow=fbm(u,ivec2(3),4,.6,3);float fine=fbm(u,ivec2(160),2,.8,5);float h;float open_=0.;vec3 col;
 if(kind_<.5){Cel a=cel(bend(u,ivec2(n),2,.25,7),ivec2(n),.95,9);Cel b=cel(bend(u,ivec2(n*2),2,.25,11),ivec2(n*2+3),.95,13);vec4 r=r4(a.id,15);float pa=1.-smoothstep(.02,.16+.10*r.x,a.edge);float pb=1.-smoothstep(.02,.18,b.edge);float wall=max(pa,.62*pb);
  float big=holes*smoothstep(.10,.55,spots(bend(u,ivec2(12),3,.4,17),ivec2(9),.45,.12,19));h=mix(.12+.35*r.y,1.,wall)*(1.-.85*big);open_=(1.-wall)*.8+big;col=mix(c_deep,c_main,smoothstep(.10,.80,h));}
 else{Cel a=cel(u,ivec2(n),.72,9);vec4 r=r4(a.id,15);float b=1.-exp(-a.edge*(9.+4.*r.x));h=.25+.72*b+.05*(r.y-.5);col=c_main*(1.+tones*.10*(r.z-.5));col=mix(col*.72,col,smoothstep(.0,.35,b));float lost=holes*step(r.w,.05);h-=.55*lost*b;open_=.5*(1.-b);}
 s.col=col*(1.+tones*.22*slow+.05*fine);s.h=h+.02*fine;s.rough=mix(.94,.62,step(.5,kind_)*.6);s.ao=mix(1.,.45,sat(open_));
}
