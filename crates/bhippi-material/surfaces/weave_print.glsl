//! name: Printed cloth
//! kind: cloth
//! about: Woven cloth with colour printed on it: camouflage, dots, small flowers, stripes.
//! size: 0.6
//! deep: 0.0004
//! lay: own
//! needs cloth_tools
//! set print_ 0 0..3 Camouflage, dots, small flowers, stripes
//! set repeats 6 1..40 How often it comes in a tile
//! set pattern 1 0..8 Plain, twill 2:1, denim 3:1, twill 2:2, herringbone, satin 5, satin 8, basket, rep
//! set threads_ 720 60..900 Threads in a tile
//! set ripstop 0 0..90 Squares of strong threads in a tile (0 none)
//! set slub 0.25 0..1 Thick and thin places
//! set washed 0.3 0..1 Print rubbed off the high places
//! set crisp 0.7 0..1 Soft or sharp borders
//! color main #6b6a4c The cloth
//! color second #3f4a33 Second colour
//! color third #4d3a2a Third colour
//! color fourth #1e1f1b Fourth colour
//! look sheen=0.10
void surface(vec2 u,inout Surf s){
 int k=int(pattern+.5);int g=pairs(k);ivec2 n=ivec2(max(int(threads_)/g,1)*g);Thread t=threads(u,n,k,vec2(1.),slub,3);float fib=fibre_(t,n,.55,11);float tone=r1(t.id,13)-.5;float slow=fbm(u,ivec2(3),4+Z0,.55,21);float mid=fbm(u,ivec2(40),3+Z0,.7,23);
 int m=int(repeats+.5);vec2 q=u+.0009*vec2(gn(u,ivec2(150),25),gn(u,ivec2(150),27));float soft=mix(.16,.02,crisp);vec3 c=c_main;
 if(print_<.5){vec2 b=bend(q,ivec2(m),3+Z0,.55,29);// three plates, one over the other, blots drawn long
  float a1=fbm(b,ivec2(m,m*2),4+Z0,.42,31);float a2=fbm(b+.31,ivec2(m,m*2),4+Z0,.42,41);float a3=fbm(b+.67,ivec2(m+1,m*2+3),4+Z0,.45,51);c=mix(c,c_second,smoothstep(-soft,soft,a1-.02));c=mix(c,c_third,smoothstep(-soft,soft,a2-.24));c=mix(c,c_fourth,smoothstep(-soft,soft,a3-.42));}
 else if(print_<1.5){vec2 p=q*float(m);vec2 f=min(abs(fract(p)-.5),9.);float d=min(length(f),length(.5-f));c=mix(c,c_second,smoothstep(.012+soft*.3,-soft*.1,d-.17));}
 else if(print_<2.5){for(int i=0;i<9+Z0;i++){vec2 p=q*float(m);ivec2 cc=ivec2(floor(p))+ivec2(i%3-1,i/3-1);vec4 r=r4(wr(cc,ivec2(m)),33);vec2 f=p-vec2(cc)-.5-(r.xy-.5)*.55;float a=atan(f.y,f.x)+r.z*6.28;float l=length(f);float w=.20+.10*r.w;float pet=w*(.72+.28*cos(a*5.));float leaf=w*1.45*pow(max(cos(a*1.5+.6),0.),6.);vec3 fc=r.z<.5?c_second:c_third;c=mix(c,c_fourth,smoothstep(.02,-.02,l-leaf)*step(.35,r.w));c=mix(c,fc*(.85+.3*smoothstep(0.,w,l)),smoothstep(.015,-.015,l-pet));c=mix(c,c_main*1.05,smoothstep(.01,-.01,l-w*.20));}}
 else{float x=fract(q.x*float(m));c=mix(c,c_second,smoothstep(-soft*.1,soft*.1,.12-abs(x-.3)));c=mix(c,c_second,smoothstep(-soft*.1,soft*.1,.022-abs(abs(x-.3)-.18)));c=mix(c,c_third,smoothstep(-soft*.1,soft*.1,.03-abs(x-.8)));}
 float rib=0.;if(ripstop>.5){vec2 p=u*float(int(ripstop));vec2 f=abs(fract(p)-.5);rib=max(smoothstep(.455,.47,f.x),smoothstep(.455,.47,f.y));}
 c*=1.+.12*tone+.14*fib+.07*slow+.05*mid;c=mix(c,mix(c,c_main*1.35,.6),washed*smoothstep(.70,.98,t.h)*(.55+.6*slow));c*=mix(.50,1.04,smoothstep(.28,.86,t.h));c*=1.-.06*rib;
 s.col=c;s.h=t.h*.62+.03*fib+.26*rib;s.rough=.88+.03*slow;s.ao=mix(.65,1.,smoothstep(.2,.7,t.h));s.spec=.7;
}
