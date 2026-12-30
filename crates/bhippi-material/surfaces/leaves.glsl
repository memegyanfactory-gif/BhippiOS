//! name: Fallen leaves
//! kind: ground
//! about: Leaves lying over each other: beech and oak, curled and torn, with ribs and spots; needles and twigs between them.
//! size: 0.8
//! deep: 0.035
//! lay: up
//! needs: stone_tools
//! set much 0.8 0..1 A few leaves or all covered
//! set oak 0.35 0..1 Lobed leaves between
//! set curl 0.5 0..1 Flat and wet or dry and curled
//! set needles 0.35 0..1 Needles and twigs
//! set fresh 0.35 0..1 Brown and rotten, or freshly fallen
//! color main #68513b Most of the leaves
//! color second #84603f Fresh ones
//! color third #9a8556 Yellow ones
//! color dark #392e24 Rotten ones
//! color ground #322920 The ground
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),4,.55,3);vec4 b=f4(u,ivec2(24),5,.66,23);vec4 c=f4(u,ivec2(180),2,.85,41);float h=.10+.05*b.x+.03*c.x+.03*a.x;vec3 col=c_ground*(1.+.35*b.y+.30*c.y);float ro=.95;
 for(int k=0;k<9;k++){float up=float(k)/9.;int n=k<3?9:k<6?8:7;vec2 p=(u+vec2(.618,.382)*float(k)+.0025*b.xy)*float(n);ivec2 i=ivec2(floor(p));vec2 f=p-vec2(i);
  for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);uint z=hv(wr(i+g,ivec2(n)),101+k*7);vec4 r=b4(z);vec4 e=b4(hu(z+1u));vec4 m=b4(hu(z+7u));if(m.z*.5+.5>much*1.12+.2*a.y)continue;float w=r.z*3.1416;vec2 d=vec2(cos(w),sin(w));vec2 o=f-vec2(g)-.5-.42*r.xy;float l=.78+.20*r.w;float t=dot(o,d)/l+.5;if(t<-.18||t>1.)continue;
   float v=(dot(o,vec2(-d.y,d.x))-.22*e.x*(t-.4)*(t-.4))/l;float av=abs(v);bool lobes=m.w*.5+.5<oak;float tt=sat(t);float wide=(.24+.05*e.y)*pow(sin(3.1416*pow(tt,.82)),.85);if(lobes)wide*=.62+.45*abs(sin(tt*12.5+.4))*smoothstep(0.,.2,tt);else wide+=.006*sin(tt*75.);wide+=.018*b.z;
   float stalk=step(t,.02)*step(av,.010);float in_=wide-av;if(in_<0.&&stalk<.5)continue;
   float rib=1.-smoothstep(.004,.013,av);float vein=lobes?abs(fract(tt*4.+.10-1.4*av)-.5):abs(fract((tt-.75*av)*8.)-.5);vein=(1.-smoothstep(.03,.10,vein))*smoothstep(.0,.02,av);
   float z_=.16+.52*up+.07*(e.z*.5+.5)+curl*(.9*av*av*(1.+e.w)+.16*(t-.5)*(t-.5)*(1.+e.x))*.9+.10*dot(o,m.xy)+.012*b.x-.012*vein+.018*rib;
   if(z_>h){h=z_;float q=m.x*.5+.5;vec3 q_=q<.52-.25*fresh?mix(c_main,c_dark,sat(.5+.6*e.y)):q<.72?c_main:q<.90?mix(c_main,c_second,.35+.65*fresh):mix(c_main,c_third,.35+.65*fresh);q_*=1.+.20*r.w+.10*b.w+.08*c.z;
    q_=mix(q_,c_dark*.9,.60*smoothstep(.25,1.,b.w+.4*c.w+.3*e.y));q_=mix(q_,q_*vec3(.62,.55,.50),.6*(1.-smoothstep(.0,.035,in_)));q_=mix(q_,q_*1.35+.01,.50*rib+.22*vein);if(stalk>.5)q_=c_main*.7;q_*=.62+.42*up;col=q_;ro=.66+.12*e.z+.08*c.x;}}}}
 for(int k=0;k<4;k++){vec4 w=strand(u+vec2(.37,.71)*float(k),ivec2(k<3?14:6),k<3?.85:1.5,k<3?.011:.014,.4,6.28,.5,211+k*7);if(w.x>0.&&w.w<needles*1.1){float z=.30+.50*w.x*w.x+.10*w.w+.03*(1.-w.z*w.z);if(z>h){h=z;col=mix(c_main,c_third,.45*w.w)*(.55+.5*w.x)*(1.-.35*abs(w.z));ro=.75;}}}
 s.col=col;s.h=sat(h);s.rough=ro;s.ao=mix(.38,1.,smoothstep(.08,.55,h));s.spec=.8;
}
