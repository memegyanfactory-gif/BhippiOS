//! name: Woven cloth
//! kind: cloth
//! about: Real threads over and under each other: linen, poplin, canvas, satin, burlap, silk.
//! size: 0.08
//! deep: 0.0004
//! lay: own
//! needs cloth_tools
//! set pattern 0 0..8 Plain, twill 2:1, denim 3:1, twill 2:2, herringbone, satin 5, satin 8, basket, rep
//! set threads_x 160 20..320 Lengthwise threads in a tile
//! set threads_y 150 20..320 Crosswise threads in a tile
//! set full 0.93 0.4..1.1 How far the threads fill their room
//! set slub 0.4 0..1 Thick and thin places
//! set tones 0.35 0..1 How far the threads differ in tone
//! set twist_ 0.5 0..1 How far the fibres in a thread show
//! set fuzz 0.3 0..1 Loose fibres on top
//! set worn 0.15 0..1 Rubbed pale on the high places
//! set clouds 0.3 0..1 Slow changes of tone
//! set shine 0.0 0..1 Matt cotton to silk
//! set open_ 0.0 0..1 One sees through between the threads
//! color warp #a89c86 Lengthwise threads
//! color weft #b3a792 Crosswise threads
//! color worn #d2c9b8 Where it is rubbed
//! look sheen=0.14
void surface(vec2 u,inout Surf s){
 int k=int(pattern+.5);int g=pairs(k);ivec2 n=ivec2(max(int(threads_x)/g,1)*g,max(int(threads_y)/g,1)*g);
 Thread t=threads(u,n,k,vec2(full),slub,3);float fib=fibre_(t,n,.55,11);float tone=r1(t.id,13)-.5;int m=t.warp>.5?n.y:n.x;
 // Tone wanders along a thread, and some threads lie in darker bands together.
 float along=n1(t.al*.5,m/2,t.id.x*2+t.id.y,17)-.5;float band=gn(t.warp>.5?u:u.yx,ivec2(t.warp>.5?n.x/3:n.y/3,2),19);
 float slow=fbm(u,ivec2(3),4+Z0,.55,21);float mid=fbm(u,ivec2(21),3+Z0,.7,23);float hair=fuzz>.01?fuzz*fuzz_(u,34,.020,27):0.;
 vec3 c=t.warp>.5?c_warp:c_weft;c*=1.+tones*(.42*tone+.34*along+.22*band)+.24*twist_*fib+clouds*(.13*slow+.05*mid);
 float low=smoothstep(.30,.86,t.h);c*=mix(.40,1.04,low);c=mix(c,c_worn,sat(worn*smoothstep(.74,.98,t.h+.06*fib)*(.55+.8*slow+.5*mid)));c=mix(c,c*1.22+.012,hair);
 s.col=c;s.h=(t.h*.88+.05*twist_*fib+.10*hair);s.rough=mix(.90,.42,shine)-.05*fib*shine+.05*(1.-low)+.03*slow;s.ao=mix(.62,1.,smoothstep(.22,.72,t.h));
 s.alpha=open_>.01?1.-t.gap:1.;s.spec=mix(.7,1.,shine);
}
