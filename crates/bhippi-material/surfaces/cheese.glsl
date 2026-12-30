//! name: Cheese
//! kind: food
//! about: Hard cheese: waxy and close, a few round holes, or crumbly with crystals.
//! size: 0.16
//! deep: 0.007
//! needs cloth_tools
//! set holes 0.5 0..1 Round holes
//! set crumbly 0.25 0..1 Smooth cut, or broken
//! set crystals 0.2 0..1 White crystals
//! set veins 0.0 0..1 Blue mould
//! set damp 0.4 0..1 Dry or moist
//! color main #dfb452 The cheese
//! color light #ecd08a Lighter clouds
//! color vein #4d6266 Mould
//! look ior=1.45 scatter=0.55 scatter_color=1,0.72,0.35
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),4+Z0,.55,3);float mid=fbm(u,ivec2(22),4+Z0,.62,5);float fine=fbm(u,ivec2(170),3+Z0,.75,7);float h=.80;float in_=0.;
 vec2 q=bend(u,ivec2(8),2+Z0,.12,9);for(int k=0;k<3+Z0;k++){int n=k==0?4:k==1?7:15;float a=holes*(k==0?.80:k==1?.45:.30);vec2 p=(q+vec2(.31,.17)*float(k))*float(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);
  for(int i=0;i<9+Z0;i++){ivec2 g=ivec2(i%3-1,i/3-1);vec4 r=r4(wr(c+g,ivec2(n)),11+k*3);if(r.z>a)continue;float w=.42*mix(.35,1.,r.w);vec2 d=f-vec2(g)-.5-(r.xy-.5)*(1.-w*2.);float t=length(d)/w;if(t<1.){float dp=(k==0?.72:k==1?.45:.16)*sqrt(1.-t*t)*(.6+.4*r.w);if(.80-dp<h){h=.80-dp;in_=1.-smoothstep(.75,1.,t);}}}}
 Cel b=cell_(bend(u,ivec2(30),3+Z0,.6,15),ivec2(26),1.,17);vec4 r=r4(b.id,19);float br=crumbly*(1.-in_);h+=br*(.34*dot(b.to,r.xy-.5)+.12*mid+.05*fine)+.010*fine+.006*mid;
 vec3 c=mix(c_main,c_light,sat(.30+.35*slow+.28*mid));c*=1.+.03*fine+.06*(r.z-.5)*br;c=mix(c,c_main*.80,in_*.35);
 if(crystals>.01){float k=smoothstep(.2,.7,dots_(u,ivec2(48),.16*crystals,.3,21));c=mix(c,vec3(.90,.86,.76),.7*k);}
 float ro=mix(.62,.30,damp)+.05*fine+.12*br-.10*in_;if(veins>.01){vec2 v=bend(u,ivec2(6),4+Z0,.8,23);float w=1.-min(abs(gn(v,ivec2(6),25))*5.,1.);float z=sat(veins*(w*w*w*.55*smoothstep(.0,.5,slow)+1.1*smoothstep(.12,.75,dots_(bend(u,ivec2(24),3+Z0,.8,29),ivec2(11),.42,.12,27)+.25*mid)+.75*smoothstep(.1,.9,in_)*step(.4,r.w))-.10+.18*fine);c=mix(c,c_vein*(1.+.3*fine),z*.85);h-=.10*z;ro=mix(ro,.85,z);}
 s.col=c;s.h=sat(h);s.rough=ro;
}
