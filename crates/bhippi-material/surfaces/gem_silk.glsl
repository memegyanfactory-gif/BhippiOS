//! name: Stone with silk or fire
//! kind: gems
//! about: Tiger eye: fine fibres in bands. Opal: patches that burn in every colour.
//! size: 0.07
//! deep: 0.00004
//! set fibres_ 1.0 0..1 Fibres in bands
//! set fire 0.0 0..1 Patches of every colour
//! set size_ 0.5 0..1 How big the patches are
//! color main #8a4f14 The stone
//! color second #2e1606 Its dark tone
//! color line #1a0d04 The darkest bands
//! color light #e0a040 Where it shines
//! look coat=1 coat_rough=0.03 coat_bump=0.2 ior=1.6
vec3 hue_(float t){return clamp(vec3(1.5-abs(4.*t-3.),1.5-abs(4.*t-2.),1.5-abs(4.*t-1.)),0.,1.);}
void surface(vec2 u,inout Surf s){
 float fine=fbm(u,ivec2(90),3,.7,7);float slow=fb(bend(u,ivec2(3),3,.5,3),ivec2(3),4,.6,5);vec3 col=mix(c_second,c_main,smoothstep(.15,.75,slow));
 if(fibres_>0.){vec2 p=u+vec2(0,gn(u,ivec2(2,3),23)*.10+.04*gn(u,ivec2(4,7),25));float b=fb(p,ivec2(2,7),4,.6,27);float silk=.5+.5*fbm(p,ivec2(4,150),2,.8,29);float g=smoothstep(.35,.75,b)*(.5+.6*silk);vec3 a=mix(c_second,c_main,smoothstep(.25,.6,b));a=mix(a,c_light,g*g);a=mix(a,c_line,smoothstep(.40,.15,b)*.7);col=mix(col,a,fibres_);}
 if(fire>0.){int n=int(mix(17.,6.,size_)+.5);vec2 q=bend(u,ivec2(8),2,.18,31);for(int k=0;k<2;k++){Cel c=cel(q,ivec2(n+k*4),.95,33+k*9);vec4 r=r4(c.id,37+k);float in_=smoothstep(-.01,.10,c.edge)*smoothstep(.25,.65,fb(u,ivec2(4),3,.6,39+k));vec2 w=vec2(cos(r.w*6.28),sin(r.w*6.28));float line_=.86+.14*sin(dot(c.to,w)*46.);vec3 f=pow(hue_(fract(r.x*.66+.03+.10*dot(c.to,w))),vec3(1.5));col=mix(col,f*line_*(.35+.9*r.z)+.04,fire*in_*step(.36,r.y)*(.35+.6*r.z));}}
 s.col=col*(1.+.03*fine);s.h=.5;s.rough=.10;s.ao=1.;s.spec=1.;
}
