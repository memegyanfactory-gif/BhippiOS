//! name: Marble
//! kind: stones
//! about: Clouds and veins that run through each other, some wide and soft, some thin and sharp.
//! size: 1.4
//! deep: 0.00008
//! set veins 0.55 0..1 How strong the veins are
//! set thin 0.5 0..1 Fine hair veins
//! set clouds 0.5 0..1 Clouds in the ground
//! set gold 0.0 0..1 Golden stain beside the veins
//! set polish 0.9 0..1 How far it is polished
//! color main #e9e7e2 The ground
//! color vein #6d7075 The veins
//! color cloud #c9cacb The clouds
//! color gold #a9824a The stain
//! look scatter=0.35 ior=1.49
void surface(vec2 u,inout Surf s){
 vec2 q=u+.10*vec2(fbm(u,ivec2(2),4,.52,3),fbm(u,ivec2(2),4,.52,5));vec2 p=q+.030*vec2(fbm(u,ivec2(7),4,.55,7),fbm(u,ivec2(7),4,.55,9));
 float a=abs(gn(p,ivec2(2,3),11)+.25*gn(p,ivec2(4,7),12));float b=abs(gn(p+.4,ivec2(3,2),13)+.35*gn(p,ivec2(9,6),14));float c=abs(gn(p+.7,ivec2(6,7),15)+.3*gn(p,ivec2(17),16));
 float w=.35+.9*fb(u,ivec2(3),3,.5,17);float big=pow(1.-smoothstep(0.,.13*w,a),1.7)*fb(u+.2,ivec2(2),3,.5,19);float mid=pow(1.-smoothstep(0.,.055*w,b),1.5)*smoothstep(.35,.7,fb(u+.6,ivec2(3),3,.5,21));float hair=pow(1.-smoothstep(0.,.030,c),1.6)*smoothstep(.42,.72,fb(u,ivec2(4),3,.5,23));
 float soft_=smoothstep(.45,0.,a)*.35;float cl=smoothstep(.25,.95,fb(p,ivec2(2),6,.58,25));float grain=fbm(u,ivec2(170),3,.7,27);
 vec3 col=mix(c_main,c_cloud,sat(clouds*(cl+soft_)));float v=sat(veins*(1.15*big+.85*mid)+thin*.62*hair);
 col=mix(col,c_gold,sat(gold*(smoothstep(.16,.0,a)*.7+smoothstep(.09,0.,b)*.5)*fb(u,ivec2(5),4,.6,29)));col=mix(col,c_vein,v*.88);col*=1.+.025*grain;
 s.col=col;s.h=.6+.03*grain-.12*v*(1.-polish);s.rough=mix(.55,.055,polish)+.05*v+.02*grain;
}
