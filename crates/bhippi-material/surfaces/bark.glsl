//! name: Bark
//! kind: woods
//! about: Deep furrows between long plates, cracked across, with lichen on the high places.
//! size: 0.8
//! deep: 0.024
//! set furrows 0.6 0..1 How deep the furrows are
//! set plates 0.5 0..1 Long ridges or short plates
//! set lichen 0.25 0..1 Grey green lichen
//! set moss 0.0 0..1 Moss in the furrows
//! color main #6b5a4b The ridges
//! color deep #2c201a In the furrows
//! color lichen #8f9682 Lichen
//! color moss #4a5a26 Moss
void surface(vec2 u,inout Surf s){
 // It grows along u.x (up the trunk).
 vec2 q=bend(u,ivec2(3,6),4,1.05,3);float r1_=1.-abs(gn(q,ivec2(3,11),5))*1.6;float r2_=1.-abs(gn(q+.3,ivec2(5,17),7))*1.7;
 Cel c=cel(bend(u,ivec2(4,10),4,.75,9),ivec2(5,12),.95,11);Cel d=cel(bend(u,ivec2(14,20),3,.6,13),ivec2(17,26),.95,15);
 float f=smoothstep(.02,.34,c.edge);float ridge_=mix(sat(.5*r1_+.5*r2_),f,.62);float crack=(1.-smoothstep(.02,.12,d.edge))*plates*smoothstep(.25,.7,ridge_);
 float layer=.5+.5*sin((ridge_*2.4+.25*fbm(u,ivec2(6,20),4,.6,17))*15.);float fine=fbm(u,ivec2(26,60),5,.68,19);float grain=fbm(u,ivec2(10,90),3,.6,23);
 float h=mix(.75,pow(ridge_,.75),mix(.35,1.,furrows));h=h*.80+.05*layer*ridge_+.055*fine+.03*grain-.16*crack;s.h=h;
 float t=smoothstep(.12,.78,h);vec3 col=mix(c_deep,c_main,t);col*=1.+.20*fine+.12*grain+.10*(r1(c.id,27)-.5)+.10*(layer-.5);
 col=mix(col,col*vec3(1.18,.96,.80),.5*smoothstep(.2,.9,fbm(u,ivec2(5),4,.6,29)));
 float li=lichen*smoothstep(.10,.55,fbm(bend(u,ivec2(9),3,.6,31),ivec2(7),5,.66,33)+.35*(t-.6));col=mix(col,c_lichen*(1.+.25*fine),sat(li*1.4));
 float mo=moss*smoothstep(.65,.15,h)*smoothstep(-.3,.4,fbm(u,ivec2(6),4,.6,37));col=mix(col,c_moss*(1.+.4*fine),sat(mo*1.5));
 s.col=col;s.rough=.90-.04*t;s.ao=mix(.35,1.,smoothstep(.05,.6,h));
}
