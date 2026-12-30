//! name: Marble
//! kind: stones
//! about: Clouds and veins that run through each other, some wide and soft, some thin and sharp.
//! size: 1.4
//! deep: 0.00008
//! needs: stone_tools
//! set veins 0.55 0..1 How strong the veins are
//! set thin 0.5 0..1 Fine hair veins
//! set clouds 0.5 0..1 Clouds in the ground
//! set gold 0.0 0..1 Golden stain beside the veins
//! set polish 0.9 0..1 How far it is polished
//! color main #e4e2dd The ground
//! color vein #6d7075 The veins
//! color cloud #c6c7c8 The clouds
//! color gold #9c7b4b The stain
//! look scatter=0.35 ior=1.49
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(2),4,.52,3);vec4 b=f4(u,ivec2(7),4,.55,23);vec4 w=f4(u,ivec2(3),4,.52,33);vec4 c=f4(u,ivec2(180),2,.85,41);vec2 q=u+.10*a.xy;vec2 p=q+.030*b.xy;
 vec4 A=g4(p,ivec2(2,3),11);vec4 B=g4(p+.37,ivec2(4,7),13);vec4 C=g4(p+.71,ivec2(10,7),15);float x=abs(A.x+.25*B.x);float y=abs(A.y+.35*B.y+.12*C.x);float z=abs(B.z+.32*C.y);float t=abs(C.z+.35*b.w);
 float wide=.35+.55*sat(.5+.62*w.x);float big=pow(1.-smoothstep(0.,.13*wide+.02,x),1.8)*sat(.55+.55*w.y);float core=(1.-smoothstep(0.,.012,x))*sat(.4+.7*w.y);float mid=pow(1.-smoothstep(0.,.055*wide+.01,y),1.5)*smoothstep(-.25,.35,w.z);float hair=pow(1.-smoothstep(0.,.030,z),1.6)*smoothstep(-.12,.40,w.w);float fine=pow(1.-smoothstep(0.,.045,t),1.6)*smoothstep(.0,.55,a.w+.3*w.x);
 float halo=smoothstep(.45,0.,x)*.35;float cl=smoothstep(-.5,.9,a.z+.45*b.z);vec3 col=mix(c_main,c_cloud,sat(clouds*(cl+halo)));float v=sat(veins*(1.05*big+.55*core+.85*mid)+thin*(.62*hair+.35*fine));
 col=mix(col,c_gold,sat(gold*(smoothstep(.16,.0,x)*.75+smoothstep(.09,0.,y)*.55)*sat(.45+.8*b.w)));col=mix(col,c_vein,v*.90);col*=1.+.022*c.x+.02*b.y;
 s.col=col;s.h=.6+.03*c.x-.12*v*(1.-polish);s.rough=mix(.55,.055,polish)+.05*v+.025*a.z+.02*c.y*(1.-polish);
}
