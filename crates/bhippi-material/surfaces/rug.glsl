//! name: Knotted rug
//! kind: cloth
//! about: Wool knotted by hand: rows of guls in deep red, every knot its own.
//! size: 0.9
//! deep: 0.003
//! lay: own
//! needs cloth_tools
//! set knots 230 80..400 Knots across a tile
//! set guls 2 1..5 Guls across a tile
//! set abrash 0.5 0..1 Bands where the dye was another one
//! set worn 0.3 0..1 Trodden pale
//! color field #6a2322 The field
//! color light #cdbb98 Light wool
//! color dark #1f2333 Dark wool
//! color rust #99502d Rust wool
//! color line #2a1614 Outlines
//! look sheen=0.35
// Which wool a knot has: 0 field, 1 light, 2 dark, 3 rust, 4 outline.
int gul(vec2 p){vec2 a=abs(p);
 // The big gul: an octagon in quarters, a smaller one and a cross in it.
 float o=max(a.x*.86,max(a.y*1.22,(a.x*.78+a.y*1.02)*.80));if(o<.30){if(o>.288)return 4;if(o>.268)return 1;if(o>.262)return 4;bool q=(p.x>0.)==(p.y>0.);float m=max(a.x,max(a.y,(a.x+a.y)*.72));
   if(m<.115){if(m>.105)return 4;if(max(a.x,a.y)<.020)return 1;if(min(a.x,a.y)<.011&&max(a.x,a.y)<.085)return q?2:2;if(abs(a.x-a.y)<.010&&max(a.x,a.y)<.075)return 1;return q?3:1;}
   if(a.y<.007||a.x<.007)return 4;vec2 b=abs(a-vec2(.195,.095));float t=max(b.x*.8+b.y,b.y*1.6);if(t<.022)return q?0:2;if(t<.036)return q?1:4;vec2 e=abs(a-vec2(.045,.178));if(e.x+e.y<.022)return q?1:3;return q?2:0;}
 return 0;}
int minor(vec2 p){vec2 a=abs(p);float d=a.x+a.y*1.15;if(d<.020)return 1;if(d<.052)return 3;if(d<.062)return 4;if(d<.090)return 2;if(d<.100)return 1;if(min(a.x,a.y)<.0085&&max(a.x,a.y)<.205)return 4;vec2 b=abs(a-vec2(.155,0));if(b.x+b.y<.026)return 1;b=abs(a-vec2(0,.145));if(b.x+b.y<.026)return 1;b=abs(a-vec2(.085,.075));if(b.x+b.y<.014)return 3;return 0;}
void surface(vec2 u,inout Surf s){
 int g=int(guls+.5);ivec2 n=ivec2(int(knots)/g*g,int(knots*1.08)/g*g);vec2 w=vec2(gn(u,ivec2(6),3),gn(u,ivec2(6),5))*.6+vec2(0,.35*gn(u,ivec2(n.x/2,n.y/2),7));vec2 p=u*vec2(n)+w;ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c)-.5;ivec2 id=wr(c,n);vec4 r=r4(id,9);
 vec2 q=(vec2(id)+.5)/vec2(n)*vec2(float(g),float(g)*1.5);q.y=q.y*1.;ivec2 gn_=ivec2(g,g*3/2>0?g*3/2:1);q=(vec2(id)+.5)/vec2(n)*vec2(gn_);int k=gul((fract(q)-.5)*vec2(.74,.70));if(k==0){int j=minor((fract(q+.5)-.5)*vec2(.80,.74));if(j>0)k=j;}
 vec3 col=k==0?c_field:k==1?c_light:k==2?c_dark:k==3?c_rust:c_line;float slow=fbm(u,ivec2(3),4+Z0,.55,11);float band=n1(u.y*14.+.25*gn(u,ivec2(9),13),14,3,15)-.5;float band2=n1(u.y*41.,41,5,17)-.5;float fib=fbm(u,ivec2(n.x*4),2+Z0,.8,19);
 // A knot is two ends of wool that lie down towards the foot of the rug.
 float e=length(f*vec2(1.55,1.05)+vec2(0,.12));float end_=n1(f.x*4.+r.x*50.,256,id.x+id.y*13,21)-.5;float z=1.-smoothstep(.25,.74,e);col*=1.+.24*(r.y-.5)+.22*end_+.16*fib;col*=1.+abrash*(k==0||k==2?1.:.4)*(.40*band+.16*band2);col*=mix(.52,1.06,z);
 float rub=worn*smoothstep(-.1,.7,slow+.3*fib);col=mix(col,mix(vec3(lum(col)),col,.7)*1.5+.02,rub*.55);s.col=col;s.h=sat(.30+.42*z*(1.-.5*rub)+.10*end_+.08*(r.z-.5)-.16*rub+.03*fib);s.rough=.93-.05*rub;s.ao=mix(.6,1.,z);s.spec=.5;
}
