//! name: Grass
//! kind: ground
//! about: A meadow seen from above: blades folded along their middle, in tufts that lean each its own way, dry ones between, dark at the foot.
//! size: 0.5
//! deep: 0.045
//! lay: up
//! needs: stone_tools
//! set long_ 0.6 0..1 Mown short or long
//! set wide_ 0.45 0..1 Fine or broad blades
//! set order 0.4 0..1 Every way, or combed one way in tufts
//! set dry 0.2 0..1 Dry blades between
//! set thin 0.15 0..1 Thin places where the earth shows
//! color root #23281a At the foot
//! color main #4f5a35 The blades
//! color tip #7f885a Towards the tips
//! color dry #9a8d66 Dry blades
//! color ground #3a2f22 The earth
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),4,.55,3);vec4 b=f4(u,ivec2(60),3,.7,23);float h=.05+.05*b.x+.02*a.x;vec3 col=c_ground*(1.+.45*b.y)*.8;float ro=.95;float bare=smoothstep(.75-.9*thin,1.25-.9*thin,a.y+.3*b.z);
 for(int k=0;k<20;k++){int n=k<7?11:k<14?15:20;float lay=float(k<7?k:k<14?k-7:k-14)/7.;float up=(k<7?.0:k<14?.30:.60)+.30*lay;float L=mix(.75,2.05,long_)*(k<14?1.:.9);float way=6.28*fract(float(k)*.381966)*(1.-.75*order)+2.6*a.z+1.2;
  vec2 q=u+vec2(.618,.382)*float(k);vec2 p=q*float(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);
  for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);uint z=hv(wr(c+g,ivec2(n)),101+k*7);vec4 r=b4(z);vec4 e=b4(hu(z+1u));float w=way+r.z*mix(3.1416,.85,order);vec2 d=vec2(cos(w),sin(w));vec2 o=f-vec2(g)-.5-.45*r.xy;float l=L*(.72+.28*r.w);float t=dot(o,d)/l+.5;if(t>0.&&t<1.){float m=t-.35;float v=dot(o,vec2(-d.y,d.x))-.55*e.x*m*m*l;
   float wide=mix(.030,.075,wide_)*(1.+.35*e.y)*float(n)/13.*(1.-smoothstep(.35,1.,t)*.92)*smoothstep(-.12,.12,t);float side=v/wide;if(abs(side)<1.){float z_=.10+.55*up+.12*(e.z*.5+.5)+.26*sin(min(t*1.25,1.)*2.4)*(.75+.25*e.x)-.05*(1.-abs(side))*1.;z_-=.5*bare;
    if(z_>h){h=z_;float lit=sat(.15+.95*up+.35*t);vec3 q_=mix(c_root,c_main,smoothstep(.0,.75,lit));q_=mix(q_,c_tip,smoothstep(.55,1.25,lit+.25*e.w)*.75);q_*=1.+.24*r.w+.10*side*sign(e.y)+.16*a.w;q_*=mix(vec3(1),vec3(1.14,1.,.78),sat(.5+.5*e.w)*.7);
     q_=mix(q_,c_dry*(.75+.35*lit)*(1.+.2*r.w),step(e.w*.5+.5,dry*(1.25-.5*up)+.25*dry*a.y)*(.65+.35*t));q_=mix(q_,c_dry,.5*smoothstep(.86,1.,t)*step(.2,e.y));q_*=1.+.07*sin(side*9.)+.05*b.w;col=q_;ro=.58+.10*r.w;}}}}}}
 s.col=col;s.h=sat(h);s.rough=ro;s.ao=mix(.28,1.,smoothstep(.08,.62,h));s.spec=.75;
}
