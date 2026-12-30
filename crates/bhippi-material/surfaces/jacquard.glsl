//! name: Damask and brocade
//! kind: cloth
//! about: Flowers woven in: the lengthwise threads shine in the pattern, the crosswise ones in the ground.
//! size: 0.36
//! deep: 0.0004
//! lay: own
//! needs cloth_tools ornament_tools
//! set across_ 2 1..6 Flowers across a tile
//! set threads_ 640 120..900 Threads in a tile
//! set frame_ 1 0..1 Bows round the flowers
//! set relief 0.5 0..1 How far the pattern stands out
//! set shine 0.6 0..1 Dull or silky
//! set worn 0.1 0..1 Rubbed
//! color main #6e2430 The pattern
//! color ground #4d1720 The ground
//! color line #b08a52 Fine lines in it
//! look sheen=0.12
void surface(vec2 u,inout Surf s){
 int m=int(threads_)/5*5;ivec2 n=ivec2(m);vec2 q=(floor(u*vec2(n))+.5)/vec2(n);int nx=int(across_+.5);vec3 d=damasks_(q,ivec2(nx,max(nx*3/4,1)));float in_=max(step(0.,d.x),step(0.,d.z)*step(.5,frame_));float cut_=step(0.,d.y)*step(0.,d.x);bool pat=in_>.5&&cut_<.5;
 // The same satin, once lengthwise and once crosswise.
 Thread t=threads(pat?u:u.yx,n,5,vec2(1.),.18,3);float fib=fibre_(t,n,.3,11);float tone=r1(t.id+ivec2(pat?0:7777,0),13)-.5;float slow=fbm(u,ivec2(3),4+Z0,.55,21);float mid=fbm(u,ivec2(30),3+Z0,.7,23);
 vec3 c=pat?c_main:cut_>.5?c_line:c_ground;c*=1.+.14*tone+.10*fib+.06*slow+.04*mid;c*=mix(.55,1.04,smoothstep(.3,.86,t.h));c=mix(c,c*1.35+.02,worn*smoothstep(.1,.6,slow+mid*.5));
 float ed=smoothstep(-.012,.012,max(d.x,frame_>.5?d.z:-1.));s.col=c;s.h=mix(t.h*.45,t.h*.35+.45*ed+.15,relief)*.9;s.rough=mix(.80,pat?.40:.56,shine)-.06*fib+.05*slow;s.ao=mix(.7,1.,smoothstep(.2,.7,t.h));s.spec=mix(.7,1.1,shine);
}
