//! name: Woven cloth
//! kind: cloth
//! about: Real yarns over and under each other: linen, denim, canvas, satin, burlap.
//! size: 0.08
//! deep: 0.0005
//! needs cloth_tools
//! set pattern 0.0 0..3 Linen (0), twill (1), satin (2), basket (3)
//! set yarns 0.5 0..1 Coarse or fine
//! set slub 0.4 0..1 How uneven the yarns are
//! set twist_ 0.6 0..1 How hard the yarns are twisted
//! set fuzz 0.35 0..1 Loose fibres on top
//! set worn 0.2 0..1 Washed out on the high places
//! set open_ 0.0 0..1 Holes between the yarns
//! color warp #8f8573 Lengthwise yarns
//! color weft #a89d89 Crosswise yarns
//! color worn #d8d0c0 Where it is worn
//! look sheen=0.35
void surface(vec2 u,inout Surf s){
 int k=int(pattern+.5);int m=int(mix(10.,46.,yarns));m=k==1?m/4*4:k==2?m/5*5:k==3?m/4*4:m/2*2;ivec2 n=ivec2(max(m,k==2?5:4));Yarn y=yarn(u,n,k,mix(.9,.0,open_),slub,3);
 float tw=twist(y,1.6,5);vec4 r=r4(y.id,7);float slow=fbm(u,ivec2(4),4,.55,9);float fib=fbm(u,ivec2(n.x*4),3,.75,11);float hair=max(scratch(u,ivec2(16),.9,.018,.4,6.28,13),scratch(u+.4,ivec2(26),.8,.03,.4,6.28,15))*fuzz;
 vec3 c=y.top<.5?c_warp:c_weft;c*=.86+.30*r.x*slub+.07;c*=1.+.20*(tw-.5)*twist_+.16*fib+.05*slow;c*=mix(.42,1.05,smoothstep(.25,.85,y.h));c=mix(c,c_worn,worn*smoothstep(.72,1.,y.h+.10*fib)*.7);c=mix(c,c*1.35,.5*hair);
 s.col=c;s.h=.10+.72*y.h+.07*(tw-.5)*twist_+.05*fib+.10*hair;s.rough=.84+.06*fib;s.ao=mix(.55,1.,smoothstep(.25,.75,y.h));s.alpha=mix(1.,y.shut,step(.02,open_));
}
