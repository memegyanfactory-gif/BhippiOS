//! name: Asphalt
//! kind: ground
//! about: Stones held in bitumen: black when new, grey and polished where wheels run.
//! size: 1.5
//! deep: 0.0065
//! set worn 0.5 0..1 New and black, or old and grey
//! set coarse 0.5 0..1 How big the stones are
//! set cracks_ 0.2 0..1 Cracks
//! set patches 0.3 0..1 Oil and tar stains
//! color main #4a4a4b The bitumen
//! color stone #8a867f The stones
void surface(vec2 u,inout Surf s){
 int n=int(mix(170.,84.,coarse));Cel a=cel(bend(u,ivec2(n),2,.35,3),ivec2(n),1.,5);Cel b=cel(bend(u,ivec2(n*2),2,.3,7),ivec2(n*2-9),1.,9);vec4 r=r4(a.id,11);vec4 k=r4(b.id,13);float slow=fbm(u,ivec2(3),5,.56,15);float mid=fbm(u,ivec2(20),4,.6,17);float fine=fbm(u,ivec2(200),2,.8,19);
 float big=step(.42,r.x)*sqrt(sat(1.-sq(a.f1*1.55)));float small=step(.35,k.x)*sqrt(sat(1.-sq(b.f1*1.6)));float h=max(big*(.55+.45*r.y),.55*small*(.6+.4*k.y));
 float cr=cracks_*cracks(u,ivec2(4),.018,.5*cracks_+.12,21);float cr2=cracks_*cracks(u+.3,ivec2(12),.024,.45*cracks_*smoothstep(.0,.6,slow+.4),23);
 float bare=smoothstep(.35,.85,h+.10*mid)*worn;vec3 st=mix(c_stone,c_stone*vec3(.72,.76,.82),r.z)*(.62+.75*(big>small*.55?r.w:k.w));vec3 bit=c_main*mix(.30,.95,worn*(.75+.25*mid))*(1.+.16*fine);
 vec3 col=mix(bit,st,bare*.9);float oil=patches*smoothstep(.35,.75,fbm(bend(u,ivec2(4),3,.5,25),ivec2(4),5,.6,27));col*=1.-.55*oil;col=mix(col,c_main*.12,sat(cr+.8*cr2));
 s.col=col*(1.+.08*slow);s.h=.30+.55*h*(1.-.25*worn)+.04*mid+.02*fine-.28*cr-.2*cr2;s.rough=mix(.88,.66,bare)-.30*oil;s.ao=1.-.5*cr;
}
