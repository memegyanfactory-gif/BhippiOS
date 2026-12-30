//! name: Peel
//! kind: food
//! about: Skin of citrus fruit: small round pits of many sizes in a waxy, glowing rind.
//! size: 0.08
//! deep: 0.0010
//! needs cloth_tools
//! set pits_n 46 14..120 Pits across a tile
//! set pitted 0.6 0..1 How deep they are
//! set tones 0.5 0..1 Clouds, greener or redder places
//! set scars 0.2 0..1 Small brown scars
//! set waxed 0.6 0..1 Dull or waxed
//! color main #d9781c The peel
//! color second #c9930f Other places
//! color pit #b4560c In the pits
//! color scar #8a6a3c Scars
//! look ior=1.45 scatter=0.35 scatter_color=1,0.5,0.12
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),4+Z0,.55,3);float mid=fbm(u,ivec2(16),3+Z0,.6,5);float fine=fbm(u,ivec2(220),2+Z0,.8,7);int n=int(pits_n);vec2 q=bend(u,ivec2(n/2),2+Z0,.14,9);
 Cel a=cell_(q,ivec2(n),1.,11);vec4 r=r4(a.id,13);float w=.13+.17*r.x*r.x;float d=(1.-smoothstep(w*.2,w*1.55,a.f1))*step(r.w,.85);Cel b=cell_(q+.37,ivec2(n*2),1.,15);vec4 e=r4(b.id,17);float d2=(1.-smoothstep(.06,.34,b.f1))*step(e.x,.45);float gland=1.-smoothstep(.30,.62,a.f1);
 float h=.74-pitted*(.42*d+.13*d2)+.08*mid+.05*slow+.012*fine;vec3 c=mix(c_main,c_second,sat(.30+tones*(.75*slow+.30*mid)));c*=1.+.05*fine+.06*(r.y-.5);c=mix(c,c_pit,.42*d+.14*d2);c=mix(c,c*1.10,gland*.3*(1.-d));
 float sr=scars>.01?scars*max(smoothstep(.1,.6,dots_(bend(u,ivec2(30),3+Z0,.8,19),ivec2(9),.30,.10,21)),.6*hairs(u,ivec2(7),.8,.012,.5,23)):0.;c=mix(c,c_scar,sat(sr)*.7);
 s.col=c;s.h=sat(h);s.rough=mix(.60,.33,waxed)+.10*d+.05*mid+.25*sr;s.ao=1.-.15*d;
}
