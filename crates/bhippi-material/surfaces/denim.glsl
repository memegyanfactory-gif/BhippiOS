//! name: Denim
//! kind: cloth
//! about: Three over one: indigo warp over a white weft, pale where it is rubbed, streaked by thick threads.
//! size: 0.10
//! deep: 0.00045
//! lay: own
//! needs cloth_tools
//! set washed 0.35 0..1 New to stonewashed
//! set streaks 0.5 0..1 Threads thick and thin, dark and pale
//! set mottle 0.35 0..1 Blotches of the wash
//! set fuzz 0.25 0..1 Loose fibres
//! set creased 0.0 0..1 Pale lines where it was folded
//! color warp #2c3d58 The dyed threads
//! color weft #b9bdc0 The white threads
//! color worn #8fa3b8 The dyed threads where they are rubbed
//! look sheen=0.10
void surface(vec2 u,inout Surf s){
 ivec2 n=ivec2(224,140);Thread t=threads(u,n,2,vec2(1.04,.86),.45,3);float fib=fibre_(t,n,.6,11);int m=t.warp>.5?n.y:n.x;int who=t.id.x*2+t.id.y;
 float tone=r1(t.id,13)-.5;float along=n1(t.al*.25+3.*r1(t.id,15),m/4,who,17)-.5;float spot=n1(t.al,m,who,19)-.5;float band=gn(u,ivec2(46,2),21);
 float slow=fbm(u,ivec2(2,3),4+Z0,.6,23);float mid=fbm(bend(u,ivec2(9),2+Z0,.5,25),ivec2(16,12),4+Z0,.72,27);float hair=fuzz*fuzz_(u,44,.018,29);
 // Rope dye lies on the outside of a thread only: what is rubbed is pale.
 float fold=0.;if(creased>.01){float a=abs(gn(bend(u,ivec2(3),3+Z0,.5,31),ivec2(3,2),33));fold=creased*pow(1.-smoothstep(0.,.24,a),2.)*smoothstep(-.15,.55,gn(u,ivec2(5),37)+.5*mid)*(.35+.9*fb(u,ivec2(24,30),3+Z0,.7,35));}
 float rub=sat(smoothstep(.55,1.,t.h)*(.25+1.15*washed)+washed*(.30*mottle*mid+.22*slow)-.10+.28*streaks*(along+tone*.7)+.16*spot+.16*fib+.8*fold);
 vec3 warp=mix(c_warp,c_worn,rub);warp*=1.+streaks*(.42*tone+.40*along+.14*band)+.18*spot+.12*fib;vec3 weft=c_weft*(1.+.16*tone+.10*fib)*mix(vec3(1),c_warp/max(max(c_warp.r,c_warp.g),c_warp.b)*.75+.25,.45);
 vec3 c=t.warp>.5?warp:weft;c*=mix(.30,1.06,smoothstep(.26,.86,t.h));c*=1.+.10*slow+.08*mottle*mid;c=mix(c,c*1.3+.02,hair);
 s.col=c;s.h=t.h*.88+.05*fib+.08*hair;s.rough=.88+.05*mid*.5-.04*rub;s.ao=mix(.6,1.,smoothstep(.2,.7,t.h));s.spec=.6;
}
