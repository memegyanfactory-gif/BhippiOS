//! name: Knitted
//! kind: cloth
//! about: Loops of wool, one through the other.
//! size: 0.12
//! deep: 0.0024
//! set fine_ 0.4 0..1 Coarse or fine
//! set fuzz 0.5 0..1 Fluff
//! set uneven 0.35 0..1 Hand made
//! set ribs 0.0 0..1 Ribs
//! color main #b9aa93 The wool
//! color dark #6d5f4c Between the loops
//! look sheen=0.55
void surface(vec2 u,inout Surf s){
 int nx=int(mix(8.,26.,fine_));nx+=nx%2;ivec2 n=ivec2(nx,int(float(nx)*1.35));vec2 q=u+uneven*.12*vec2(gn(u,ivec2(5),3),gn(u,ivec2(6),5))/vec2(n)*2.;vec2 p=q*vec2(n);float h=0.;float al=0.;float ac=0.;ivec2 who=ivec2(0);
 // Every column is a row of Vs: two legs that lean to the middle and lie on the ones below.
 for(int j=-1;j<=1;j++){vec2 c=vec2(floor(p.x),floor(p.y)+float(j));vec2 f=vec2(p.x-c.x-.5,p.y-c.y);float side=f.x<0.?-1.:1.;float t=f.y-.5;if(t<-.85||t>.85)continue;float mid=mix(.10,.31,smoothstep(-.8,.75,t));float d=(abs(f.x)-mid)/.215;if(abs(d)<1.){float z=sqrt(1.-d*d)*.62+.36*smoothstep(.85,-.55,t);if(z>h){h=z;al=t+side*.2;ac=d*side;who=wr(ivec2(c),n)*2+ivec2(side>0.?1:0,0);}}}
 float tw=.5+.5*sin(6.28318*(al*2.6+ac*.42)+2.*r1(who,7));float fib=fbm(u,ivec2(nx*7),3,.8,9);float hair=fuzz*max(scratch(u,ivec2(18),.9,.022,.4,6.28,11),scratch(u+.3,ivec2(31),.8,.03,.4,6.28,13));float rib=ribs*(.5+.5*cos(6.2831853*u.x*float(nx)/4.));
 vec3 c=mix(c_dark,c_main,smoothstep(.12,.75,h));c*=1.+.24*(tw-.5)+.22*fib+.05*fbm(u,ivec2(3),3,.5,15)+.10*(r1(who,17)-.5);c=mix(c,c_main*1.25,.45*hair);
 s.col=c;s.h=sat(.06+.66*h+.08*(tw-.5)*h+.05*fib+.08*hair)*mix(1.,.55+.45*rib,ribs);s.rough=.92;s.ao=mix(.5,1.,smoothstep(.1,.7,h));
}
