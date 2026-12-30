//! name: Layered stone
//! kind: stones
//! about: Sandstone, limestone, travertine or onyx: laid down in beds one after the other, with pores, grains and thin dark seams.
//! size: 1.1
//! deep: 0.005
//! lay: up
//! needs: stone_tools
//! set layers 0.45 0..1 How strong the beds show
//! set count 0.4 0..1 How many beds
//! set wavy 0.4 0..1 Straight or wavy
//! set grains 0.6 0..1 Sandy grain
//! set holes 0.0 0..1 Holes along the beds, as travertine has them
//! set seams 0.3 0..1 Thin dark seams
//! set shells 0.0 0..1 Bits of shell
//! set polish 0.0 0..1 Rough, or cut and polished
//! color main #b7a184 The stone
//! color dark #8d7258 Dark beds
//! color light #cbbba0 Pale beds
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(2,3),6,.55,3);vec4 b=f4(u,ivec2(18),5,.64,23);vec4 c=f4(u,ivec2(220),2,.9,41);
 float n=floor(mix(4.,20.,count));float y=u.y+wavy*(.085*a.x+.012*b.x)+.0016*b.y;vec2 q=vec2(u.x,y);vec4 l=g4(q,ivec2(1,int(n)),7);vec4 m=g4(q,ivec2(2,int(n)*4),9);vec4 f=g4(q,ivec2(5,int(n)*13),11);
 float t=.5+.52*l.x+.30*m.x+.20*f.x+.12*b.z;vec3 col=mix(c_main,ramp3(c_dark,c_main,c_light,t),layers);col*=mix(vec3(1),vec3(1.10,1.,.86),layers*sat(.5+.7*l.y+.3*m.y)*.8);col*=1.+.07*b.w+.09*a.y+grains*(.10*c.x+.30*(sat(c.z-.3)-sat(-c.z-.3)));
 float seam=seams*smoothstep(.06,.0,abs(l.z+.35*m.z+.05*b.x))*smoothstep(-.3,.5,a.z+.3*b.y);col=over(col,c_dark*.55,.7*seam);
 float hole=0.;if(holes>.01){vec2 w=q+vec2(.004,.0016)*b.xy;float some=smoothstep(-.15,.45,m.y+.5*l.w);hole=max(smoothstep(.10,.45,spots(w,ivec2(13,44),.75*holes,.18,19))*some,.85*smoothstep(.10,.5,spots(w+.4,ivec2(38,95),.60*holes,.2,23))*smoothstep(-.4,.3,m.w+.3*l.w));}
 float bit=0.;if(shells>.01){bit=shells*smoothstep(.0,.3,spots(u+.007*b.xy,ivec2(70,90),.16,.15,29));col=over(col,c_light*1.12,.6*bit);}
 col=over(col,c_dark*.42,.62*hole);
 s.col=col;s.h=.60+(1.-polish)*(.09*(t-.5)*layers+.045*b.x+.045*c.x*grains-.07*seam+.03*bit)-.42*hole;s.rough=mix(.89+.05*c.y*grains,.16+.05*b.x+.05*(t-.5),polish)+.45*polish*hole;s.ao=1.-.5*hole;
}
