//! name: Sponge and crumb
//! kind: food
//! about: Full of holes of every size, thin walls between: sponge, the inside of bread, foam, pumice.
//! size: 0.1
//! deep: 0.006
//! needs cloth_tools
//! set big 12 3..40 Big holes across a tile
//! set many 0.6 0..1 How many big holes
//! set fine_ 0.6 0..1 Small holes between
//! set stretch 0.2 0..1 Holes drawn long
//! set ragged 0.5 0..1 Clean or torn rims
//! set damp 0.0 0..1 Damp
//! color main #d6a53f The walls
//! color deep #7a4f12 Down in the holes
//! color light #ecc873 Thin rims
//! look scatter=0.2 scatter_color=1,0.7,0.3
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),4+Z0,.55,3);float fine=fbm(u,ivec2(150),3+Z0,.75,5);float h=.86+.05*slow+.05*fine;float rim=0.;float deepest=0.;int n0=int(big);
 for(int k=0;k<5+Z0;k++){int n=n0;if(k==1)n=n0*3/2;if(k==2)n=n0*5/2;if(k==3)n=n0*4;if(k==4)n=n0*6;float part=k<2?many*.75:fine_*(k==4?1.:.85);float wide=k<2?1.:.85;vec2 q=bend(u,ivec2(n*2),2+Z0,.20+.45*ragged,7+k*5)+vec2(.31,.17)*float(k);vec2 p=q*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);ivec2 m=ivec2(n);float t=-1.;
  for(int i=0;i<9+Z0;i++){ivec2 g=ivec2(i%3-1,i/3-1);vec4 r=r4(wr(c+g,m),9+k*5);if(r.z>part)continue;float w=.5*wide*mix(.30,1.,r.w);vec2 d=f-vec2(g)-.5-(r.xy-.5)*(1.-w);d.x*=1.+stretch*1.2;t=max(t,1.-length(d)/w);}
  float dp=(k==0?.80:k==1?.62:k==2?.45:k==3?.30:.18)*smoothstep(0.,.62,t);float z=.86-dp;if(t>0.&&z<h){h=z;deepest=max(deepest,dp);}rim=max(rim,(1.-smoothstep(0.,.16,abs(t+.05)))*(k<3?1.:.5));}
 float low=smoothstep(.84,.05,h);vec3 c=mix(c_main,c_deep,low*.80);c=mix(c,c_light,rim*.45*(1.-low));c*=1.+.07*slow+.10*fine;c*=1.-.35*damp;s.col=c;s.h=sat(h);s.rough=mix(.92,.55,damp)+.04*fine;s.ao=mix(1.,.62,low);s.spec=.6;
}
