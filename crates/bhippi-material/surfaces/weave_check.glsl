//! name: Woven in colours
//! kind: cloth
//! about: Threads of several colours, laid out both ways: gingham, tartan, houndstooth, pinstripe, tweed.
//! size: 0.16
//! deep: 0.0006
//! lay: own
//! needs cloth_tools
//! set pattern 3 0..8 Plain, twill 2:1, denim 3:1, twill 2:2, herringbone, satin 5, satin 8, basket, rep
//! set plan 2 0..5 One colour each way, gingham, tartan, houndstooth, pinstripe, window check
//! set threads_ 192 32..320 Threads in a tile, each way
//! set repeats 2 1..12 How often the plan comes in a tile
//! set full 1.0 0.4..1.1 How far the threads fill their room
//! set slub 0.35 0..1 Thick and thin places
//! set mixed 0.35 0..1 Fibres of other tones spun in
//! set nubs 0.0 0..1 Knots of coloured wool
//! set fuzz 0.4 0..1 Loose fibres on top
//! set shine 0.0 0..1 Matt wool to silk
//! color main #7d2a2c First colour
//! color second #23382f Second colour
//! color third #1c1f2a Third colour
//! color fourth #c9b377 Fine lines
//! color nub #a5552f Knots
//! look sheen=0.30
// Which colour a thread has, by its number in the plan (0 to 1).
int dye(float x,int p,int nth,float m){
 if(p==0)return nth;
 if(p==1)return fract(x)<.5?0:1;
 if(p==2){float a=abs(fract(x)*2.-1.);// a sett is the same read from both ends
  return a<.05?3:a<.30?0:a<.34?2:a<.40?0:a<.44?2:a<.70?1:a<.73?3:a<.90?1:a<.94?2:1;}
 if(p==3){int k=int(floor(x*m+.01));return (k%8)<4?0:1;}
 if(p==4){return nth==1?0:(fract(x)*m<1.?1:0);}
 float b=fract(x)*m;return b<2.?2:0;}
void surface(vec2 u,inout Surf s){
 int k=int(pattern+.5);int p=int(plan+.5);int rep=int(repeats+.5);int g=k==4?32:k==1?12:k==5?40:8;int each=max(int(threads_)/rep/g,1)*g;int m=each*rep;ivec2 n=ivec2(m);
 Thread t=threads(u,n,k,vec2(full),slub,3);float fib=fibre_(t,n,.55,11);int nth=t.warp>.5?0:1;float x=(float(t.id.x)+.5)/float(each);int d=dye(p==3?float(t.id.x)/float(each):x,p,nth,float(each));
 vec3 c=d==0?c_main:d==1?c_second:d==2?c_third:c_fourth;int who=t.id.x*2+t.id.y;float tone=r1(t.id,13)-.5;float along=n1(t.al*.5,m/2,who,17)-.5;float speck=n1(t.al*2.+t.ac*.8,m*2,who,19);
 float slow=fbm(u,ivec2(3),4+Z0,.55,21);float mid=fbm(u,ivec2(26),3+Z0,.75,23);float hair=fuzz*fuzz_(u,40,.022,27);
 float l=lum(c);c*=1.+.14*tone+.12*along+.20*fib;c=mix(c,mix(vec3(l)*1.9+.03,c*.45,step(.5,speck)),mixed*.55*smoothstep(.30,.02,min(speck,1.-speck)));c*=1.+.07*slow+.05*mid;
 float nb=0.;if(nubs>.01){vec2 q=bend(u,ivec2(40),2+Z0,.35,31);nb=smoothstep(.10,.45,dots_(q,ivec2(26),.34*nubs,.25,33));vec4 r=r4(ivec2(floor(u*9.)),35);c=mix(c,mix(c_nub,c_fourth,step(.6,r.x))*(1.+.3*fib),nb*.85);}
 float low=smoothstep(.28,.86,t.h);c*=mix(.42,1.05,low);c=mix(c,c*1.25+.015,hair);
 s.col=c;s.h=t.h*.82+.06*fib+.09*hair+.14*nb;s.rough=mix(.92,.45,shine)+.03*slow;s.ao=mix(.6,1.,smoothstep(.2,.7,t.h));s.spec=mix(.6,1.,shine);
}
