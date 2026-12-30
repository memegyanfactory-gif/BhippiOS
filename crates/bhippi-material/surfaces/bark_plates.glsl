//! name: Bark in plates
//! kind: woods
//! about: Thick plates like a puzzle, layer on layer, with deep dark cracks between them.
//! size: 0.9
//! deep: 0.026
//! lay: own
//! set big 0.45 0..1 Small scales or large plates
//! set tall 0.45 0..1 Round plates or long ridges
//! set open_ 0.35 0..1 How wide the furrows are
//! set layers_ 0.6 0..1 Thin layers that flake off
//! set lichen 0.2 0..1 Grey green lichen
//! color main #77604f The plates
//! color fresh #9d6f55 Where a flake fell off
//! color deep #2b1d18 In the cracks
//! color lichen #949a86 Lichen
void surface(vec2 u,inout Surf s){
 int nx=int(mix(12.,5.,big)+.5);int ny=int(float(nx)*mix(1.,.22,tall)+.5);vec2 q=bend(u,ivec2(nx,ny),4,.36,3);Cel c=cel(q,ivec2(nx,ny),.95,5);vec4 r=r4(c.id,7);
 float w=(.022+.050*r.x*r.x+.03*smoothstep(-.2,.8,gn(u,ivec2(7),8)))*(.45+1.6*open_);float e=c.edge+.022*fbm(u,ivec2(40),3,.7,9);float in_=smoothstep(w*.55,w*1.15,e);
 // Each plate is a pile of thin flakes; their borders run like lines on a map.
 float hill=sat((e-w)*2.6)+.42*fbm(bend(u,ivec2(9),3,.6,11),ivec2(9,7),5,.62,13)+.22*(r.y-.5);float steps=mix(3.,8.,layers_);float t=hill*steps;float st=floor(t);float f=t-st;float level=(st+smoothstep(.72,1.,f))/steps;float lip=smoothstep(.55,.95,f)*(1.-smoothstep(.95,1.,f));
 float fine=fbm(u,ivec2(120,90),4,.78,15);float mid=fbm(u,ivec2(26,20),4,.7,17);float fresh=step(.62,r1(ivec2(int(st)+c.id.x*7,c.id.y),19));
 in_*=mix(1.,smoothstep(w*.5,w*4.,e),.5*open_);float h=in_*(.42+.50*level)+.05*mid*in_+.035*fine;s.h=h+.10*(1.-in_)*(.5+.5*mid);
 vec3 col=mix(c_main,c_fresh,.55*fresh*in_+.25*lip);col*=1.+.20*mid+.17*fine+.24*(r.z-.5)-.20*smoothstep(.0,.25,f)*(1.-smoothstep(.25,.6,f))*layers_;col=mix(c_deep*(1.+.3*fine),col,in_);
 float li=lichen*in_*smoothstep(.15,.6,fbm(bend(u,ivec2(8),3,.6,21),ivec2(6),6,.68,23)+.25*level);col=mix(col,c_lichen*(1.+.22*fine),sat(li*1.3));s.col=col;s.rough=.90-.10*lip;s.ao=mix(.28,1.,smoothstep(w*.4,w*2.2,e));
}
