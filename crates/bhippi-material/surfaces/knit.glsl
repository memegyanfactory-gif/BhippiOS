//! name: Knitted
//! kind: cloth
//! about: Loops of yarn, each drawn through the one below: fine jersey, ribs, thick wool, cables.
//! size: 0.12
//! deep: 0.0022
//! lay: own
//! needs cloth_tools
//! set columns 24 8..200 Columns of stitches in a tile
//! set tall 0.76 0.5..1.2 Height of a stitch to its width
//! set fat 0.94 0.5..1.2 Thick or thin yarn
//! set plies 0.6 0..1 How far the twisted plies show
//! set uneven 0.35 0..1 Made by hand
//! set ribs 0 0..4 Columns raised between sunk ones (0 none)
//! set cable 0.0 0..1 Ropes that cross each other
//! set fuzz 0.5 0..1 Fluff
//! set mixed 0.2 0..1 Fibres of other tones
//! color main #b9ad98 The yarn
//! color second #d9cfbd Light fibres
//! color dark #4d4336 Between the loops
//! look sheen=0.35
// One place of plain knitting: how high, along the yarn, across it, which leg.
vec4 leg(vec2 p,float wide){vec4 o=vec4(0);float cx=floor(p.x);float near_=fract(p.x)<.5?-1.:1.;
 for(int i=0;i<6+Z0;i++){float row=floor(p.y)+float(i%3-1);float col_=cx+(i<3?0.:near_);vec2 f=vec2(p.x-col_-.5,p.y-row-.5);float side=f.x<0.?-1.:1.;float t=f.y/.90;if(abs(t)>=1.)continue;
  // Two legs lean out to the top; the foot of each lies over the head of the one below.
  float mid=.255+.165*sin(clamp(f.y*2.2,-1.57,1.57));float w=wide*.262*sqrt(sqrt(1.-t*t));float d=(abs(f.x)-mid)/w;if(abs(d)>=1.)continue;
  float h=.20+.46*sqrt(1.-d*d)+.30*smoothstep(1.,-.75,t);if(h>o.x)o=vec4(h,f.y+row,d*side,col_*2.+(side>0.?1.:0.)+row*31.);}
 return o;}
void surface(vec2 u,inout Surf s){
 int per=int(ribs+.5);int g=cable>.5?12:per>0?per+1:1;int nx=max(int(columns)/g,1)*g;ivec2 n=ivec2(nx,max(int(float(nx)/tall)/(cable>.5?16:1),1)*(cable>.5?16:1));
 vec2 q=u+uneven*vec2(.30*gn(u,ivec2(max(nx/3,2)),3)+.14*gn(u,ivec2(nx),4),.30*gn(u,ivec2(max(nx/3,2)),5)+.14*gn(u,ivec2(nx),6))/vec2(n);vec2 p=q*vec2(n);float sunk=0.;float lift=1.;vec4 a=vec4(0);
 if(cable>.5){float x=mod(p.x,12.);float base=p.x-x;if(x<8.){// two ropes of three columns that change places
   float turn_=p.y/16.*6.2831853;float sway=cos(turn_);float over_=sin(turn_)>0.?1.:-1.;float xa=x-4.-1.75*sway;float xb=x-4.+1.75*sway;vec4 A=vec4(0);vec4 B=vec4(0);
   if(abs(xa)<1.95)A=leg(vec2(xa/1.3+1.5+base,p.y),fat);if(abs(xb)<1.95)B=leg(vec2(xb/1.3+4.5+base,p.y),fat);float cross_=abs(sin(turn_));
   float ha=A.x>0.?A.x*.55+.50*sqrt(max(1.-sq(xa/2.),0.))-.10+.17*over_*cross_:0.;float hb=B.x>0.?B.x*.55+.50*sqrt(max(1.-sq(xb/2.),0.))-.10-.17*over_*cross_:0.;a=ha>hb?A:B;lift=max(ha,hb)/max(a.x,.01);if(a.x<=0.)sunk=1.;}
  else{sunk=1.;}}
 else if(per>0){float x=mod(p.x,float(per+1));float base=p.x-x;float room=float(per+1);float w=room-.42;if(x<w){a=leg(vec2(x/w*float(per)+base,p.y),fat);lift=.62+.42*sqrt(max(1.-sq((x/w-.5)*1.9),0.));}else sunk=1.;}
 else a=leg(p,fat);
 // The back of the knitting: short bows that lie crosswise.
 if(sunk>.5){vec2 b=vec2(p.x,p.y*1.0);float row=floor(b.y);vec2 f=vec2(fract(b.x+.5*mod(row,2.))-.5,fract(b.y)-.5);float v=(f.y+.15*cos(f.x*6.2831853)-.02)/.42;if(abs(v)<1.)a=vec4(.16+.34*sqrt(1.-v*v)*(.75+.25*cos(f.x*6.2831853)),b.x*1.2,v,row*2.);else a=vec4(.10,0,0,0);lift=cable>.5?.85:.40;}
 float h=a.x*lift;int who=int(a.w)&255;vec2 y=plied(a.y*1.9,a.z,who,7);float fib=fbm(u,ivec2(nx*8,nx*8),2+Z0,.8,9);
 float hair=fuzz>.01?fuzz*fuzz_(u,clamp(nx,18,48),.022,11):0.;float slow=fbm(u,ivec2(3),4+Z0,.55,15);float stitch=r1(wr(ivec2(floor(p)),n),17)-.5;
 vec3 c=mix(c_dark,c_main,smoothstep(.06,.56,h));c*=1.+plies*(.36*(y.x-.7)+.30*y.y)+.08*fib+.10*stitch+.07*slow;c=mix(c,c_second,sat(mixed*(smoothstep(.1,.8,y.y)+.4*fib)));c=mix(c,mix(c_main,c_second,.6),.45*hair);
 s.col=c;s.h=sat(h*.80+plies*(.07*(y.x-.6)+.03*y.y)*step(.1,h)+.010*fib+.04*hair);s.rough=.93-.05*y.x*plies;s.ao=mix(.45,1.,smoothstep(.10,.62,h));s.spec=.6;
}
