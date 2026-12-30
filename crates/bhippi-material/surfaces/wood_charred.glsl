//! name: Charred wood
//! kind: woods
//! about: Burnt black: scales with cracks between them, silver shine on top.
//! size: 0.7
//! deep: 0.011
//! lay: grain
//! set burnt 0.6 0..1 Long lines (0) or deep scales (1)
//! set ash 0.2 0..1 Grey ash in the cracks
//! color main #1a1918 The char
//! color ash #8d8a85 Ash
//! needs wood_tools
void surface(vec2 u,inout Surf s){
 Wood w=wood(u,90,.6,0.,0.,1.,3);vec2 q=bend(u,ivec2(7,14),3,.55,5);q.y+=.006*w.fibre;Cel c=cel(q,ivec2(9,24),.80,7);Cel d=cel(bend(u,ivec2(20,40),2,.5,9),ivec2(26,60),.9,11);vec4 r=r4(c.id,13);
 float cut=mix(.05,.16,burnt)*(.5+r.x);float in_=smoothstep(cut*.25,cut,c.edge);float belly_=1.-exp(-max(c.edge-cut*.3,0.)*9.);float fine_=smoothstep(.02,.10,d.edge);float grain=fbm(u,ivec2(30,220),3,.8,15);
 float h=mix(.5,.12+.72*belly_+.12*(r.y-.5),burnt)*mix(.35,1.,in_)-.07*(1.-fine_)*in_+.05*w.ring+.035*grain;s.h=h;
 float a=ash*(1.-in_)*smoothstep(-.5,.5,fbm(u,ivec2(5),4,.6,17));s.col=mix(c_main*(1.+.25*grain+.35*w.ring)*mix(.45,1.,in_),c_ash,sat(a));
 s.rough=mix(.80,.34+.10*(r.z-.5)+.09*grain,in_*fine_)+.1*a;s.spec=1.+.6*in_;s.ao=mix(.3,1.,in_);
}
