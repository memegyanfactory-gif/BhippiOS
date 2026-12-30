//! name: Net and lace
//! kind: cloth
//! about: Thin threads knotted to a net, with flowers of close stitches in it; one sees through.
//! size: 0.16
//! deep: 0.0006
//! lay: own
//! cut: 1
//! needs cloth_tools ornament_tools
//! set mesh 64 8..140 Meshes across a tile
//! set thread_ 0.13 0.04..0.35 How thick its thread is
//! set diamond 0 0..1 Six corners, or four (fishnet)
//! set flowers 2 0..6 Flowers across a tile (0 a plain net)
//! set frame_ 1 0..1 Bows round the flowers
//! set uneven 0.3 0..1 Made by hand
//! color main #e2dfd8 The thread
//! color second #f0eee9 Close stitches
//! look sheen=0.12
void surface(vec2 u,inout Surf s){
 int nx=max(int(mesh)/2,2)*2;vec2 q=u+uneven*vec2(.25*gn(u,ivec2(nx/3),3),.25*gn(u,ivec2(nx/3),5))/float(nx);float d;float knot;
 if(diamond>.5){vec2 p=vec2(q.x+q.y,q.x-q.y)*float(nx/2);vec2 f=.5-abs(fract(p)-.5);d=min(f.x,f.y);knot=length(f);}
 else{// a honeycomb of two sets of rows
  ivec2 n=ivec2(nx,max(int(float(nx)/1.732+.5),1));vec2 p=q*vec2(n);vec2 a=(fract(p)-.5)*vec2(1.,1.732);vec2 b=(fract(p+.5)-.5)*vec2(1.,1.732);vec2 g=dot(a,a)<dot(b,b)?a:b;g=abs(g);d=.5-max(g.x,dot(g,vec2(.5,.8660254)));knot=length(g-vec2(.5,.2886751));knot=min(knot,length(g-vec2(0,.5773503)));}
 float w=thread_*.5*(1.+.35*uneven*gn(u,ivec2(nx*2),7));float net=1.-d/w;float kn=1.-knot/(w*1.75);float z=max(net,kn);float in_=-1.;float cut_=-1.;float cord=0.;
 if(flowers>.5){int k=int(flowers+.5);vec2 m=u+.0012*vec2(gn(u,ivec2(70),9),gn(u,ivec2(70),11));vec3 o=damasks_(m,ivec2(k,max(k*3/4,1)));float f=max(o.x,frame_>.5?o.z:-1.);in_=f;cut_=o.y;cord=max(1.-abs(f-.0015)/.0052,(1.-abs(o.y)/.004)*step(0.,o.x));}
 float close_=step(0.,in_)*step(cut_,0.);float st=0.;float fib=fbm(u,ivec2(nx*8),2+Z0,.8,13);
 if(close_>.5){vec2 p=u*vec2(float(nx)*3.,float(nx)*2.4);p.x+=.5*mod(floor(p.y),2.);vec2 f=fract(p)-.5;st=1.-smoothstep(.15,.62,length(f*vec2(.9,1.25)));}
 float h=max(z>0.?.20+.30*sqrt(sat(z)):0.,close_*(.42+.22*st));h=max(h,cord>0.?.55+.40*sqrt(sat(cord)):0.);vec3 c=mix(c_main,c_second,close_*.6);c*=.92+.16*fib*.5+.10*st;c*=mix(.62,1.03,smoothstep(.18,.70,h));
 s.col=c;s.h=h;s.rough=.85;s.alpha=h>0.?1.:0.;s.ao=mix(.7,1.,smoothstep(.2,.6,h));s.spec=.7;
}
