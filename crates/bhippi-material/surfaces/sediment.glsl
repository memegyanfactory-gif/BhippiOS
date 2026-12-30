//! name: Layered stone
//! kind: stones
//! about: Sandstone, limestone, travertine or slate: layers laid down one after the other.
//! size: 1.1
//! deep: 0.005
//! set layers 0.45 0..1 How strong the layers show
//! set count 0.4 0..1 How many layers
//! set wavy 0.4 0..1 Straight or wavy
//! set grains 0.6 0..1 Sandy grain
//! set holes 0.0 0..1 Holes, as travertine has them
//! set split 0.0 0..1 Broken in steps, as slate is
//! color main #c9a97c The stone
//! color dark #9a6f45 Dark layers
//! color light #e0cba6 Pale layers
void surface(vec2 u,inout Surf s){
 float w=wavy*(.10*fbm(u,ivec2(2,2),4,.5,3)+.018*fbm(u,ivec2(8,10),4,.55,5));float n=floor(mix(4.,22.,count));float y=u.y+w;
 float a=gn(vec2(u.x*1.,y),ivec2(1,int(n)),7);float b=gn(vec2(u.x,y),ivec2(2,int(n*3.)),9);float c=gn(vec2(u.x,y),ivec2(3,int(n*8.)),11);float t=.5+.55*a+.35*b+.22*c;
 float fine=fbm(u,ivec2(150),3,.8,13);float mid=fbm(u,ivec2(18),5,.62,15);
 vec3 col=mix(c_main,ramp3(c_dark,c_main,c_light,t),layers);col*=1.+.10*fine*grains+.09*mid;
 float hole=0.;if(holes>.01){vec2 q=bend(vec2(u.x,y),ivec2(12,30),3,.5,17);hole=smoothstep(.10,.55,spots(q*vec2(1,1),ivec2(16,42),.60*holes,.25,19)+.12*mid)*smoothstep(-.25,.35,b+.4*a);hole=max(hole,.8*smoothstep(.1,.6,spots(q+.4,ivec2(40,90),.5*holes,.3,23)));}
 float step_=0.;if(split>.01){float k=y*n*.8+.9*fbm(u,ivec2(3,4),5,.55,25);step_=floor(k)/1.;step_=fract(step_*.38)+.0;float e=fract(k);step_=mix(step_,fract((floor(k)+1.)*.38),smoothstep(.94,1.,e));}
 col=mix(col,c_dark*.45,.75*hole);
 s.col=col;s.h=.55+.10*t*layers+.05*fine*grains+.12*mid-.5*hole+split*(.55*(step_-.5)+.06*fbm(u,ivec2(30),4,.6,29));s.rough=.86+.05*fine*grains;s.ao=1.-.6*hole;
}
