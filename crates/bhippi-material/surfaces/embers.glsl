//! name: Embers
//! kind: effects
//! about: Burning coal: grey ash on top, fire in the gaps.
//! size: 0.45
//! deep: 0.050
//! set heat_ 0.5 0..1 How hot
//! set ash 0.5 0..1 Ash on top
//! color main #1a1817 The coal
//! color ash_ #a29d97 The ash
//! look glow=2.0
void surface(vec2 u,inout Surf s){
 vec2 q=bend(u,ivec2(10),2,.35,3);Cel c=cel(q,ivec2(8),.95,5);vec4 r=r4(c.id,7);float top=1.-exp(-c.edge*6.);float grain=fbm(u,ivec2(50),4,.7,9);vec2 tilt=(r.xy-.5)*1.1;float h=sat(.12+.55*top+.22*r.z+dot(c.to,tilt)*.35*top+.05*grain);
 float glow_=(1.-smoothstep(.10,.55,h))*(.45+.75*r.w)+.28*smoothstep(.55,1.,r.w)*fb(u,ivec2(14),3,.6,11);float cr=smoothstep(.86,.97,ridge(u,ivec2(18),3,.6,13))*.6*r.w;glow_=sat(max(glow_,cr))*(.35+.9*heat_);float a=smoothstep(.40,.80,h+.12*grain)*ash*smoothstep(.2,.7,fb(u,ivec2(12),4,.7,15)+.3*r.y);
 float K=700.+850.*glow_;vec3 hot=heat(K)*pow(sat((K-680.)/800.),2.);vec3 col=mix(c_main*(1.+.25*grain),c_ash_*(.85+.25*grain),a);float g=smoothstep(.05,.45,glow_)*(1.-a*.8);s.col=mix(col,hot,g);s.glow=g;s.h=h;s.rough=mix(.72,.95,a);s.ao=mix(.55,1.,top);
}
