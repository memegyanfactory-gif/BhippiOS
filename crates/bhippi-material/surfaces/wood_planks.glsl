//! name: Planks
//! kind: woods
//! about: Boards side by side, every one from another tree, with gaps, worn edges and nails.
//! size: 1.6
//! deep: 0.006
//! lay: up
//! needs wood_tools
//! set boards 0.35 0..1 How many boards
//! set gap 0.35 0..1 How wide the gaps are
//! set uneven 0.45 0..1 How different the boards are
//! set grain 0.55 0..1 How far the grain stands out
//! set knots 0.3 0..1 Knots
//! set nails 0.5 0..1 Nails at the ends
//! set contrast 0.55 0..1 Dark rings against pale wood
//! set splits 0.25 0..1 Cracks along the boards
//! color light #a98058 Pale wood
//! color dark #5f3d25 Dark rings
//! color knot #2a1810 Knots, pores and gaps
void surface(vec2 u,inout Surf s){
 int n=int(mix(4.,16.,boards)+.5);float y=u.y*float(n);int row=int(floor(y));float fy=y-floor(y);ivec2 id=wr(ivec2(0,row),ivec2(1,n));vec4 r=r4(id,5);
 float x=u.x+r.x;float cut=fract(x);int second=int(floor(x));vec4 e=r4(ivec2(((second%1)+1)%1,id.y),9);
 // Two boards to a row: the tile is as long as both.
 float half_=.42+.16*r.y;bool two=cut>half_;float along=two?(cut-half_)/(1.-half_):cut/half_;float len=(two?1.-half_:half_)*uSize;vec4 t=r4(ivec2(two?1:0,id.y),13);
 float wide=uSize/float(n);float ex=min(along,1.-along)*len;float ey=min(fy,1.-fy)*wide;float g=mix(.0004,.0045,gap);float wav=.0011*gn(u,ivec2(26,n*3),15)*gap;
 vec2 d=vec2(ex,ey)-g+wav;float round_=.0035;float rim=min(d.x,d.y);float edge=smoothstep(-.0006,round_,rim);
 // Each board lies a little higher or lower, bowed, and has its own grain.
 vec2 q=vec2(u.x+t.x,fract(u.y*.37+t.y));q.y=t.y+(fy-.5)*wide/uSize*1.0;Wood w=wood(vec2(q.x,q.y),int(mix(170.,290.,t.z)),mix(.35,1.,t.w),knots*.6,.45,1.,21);
 float tone=(t.z-.5)*uneven;vec3 col=mix(c_light,c_dark,sat(.20+contrast*(w.ring*.95-.12)+.26*w.tone+.14*w.fibre+.55*tone));col*=1.+.10*w.fibre+.12*w.tone+.42*tone;col=mix(col,c_knot,sat(.45*w.pore));col=mix(col,mix(mix(c_light,c_dark,.70)*vec3(1.02,.78,.58),c_knot,.10+.55*w.ring),w.knot);col=mix(col,c_knot*.6,.72*w.bark);
 // Cracks run in from the ends, few of them, and close to nothing.
 float split=0.;if(splits>0.){for(int k=0;k<4;k++){vec4 z=r4(ivec2(k*2+(two?1:0),id.y),51);if(z.w>splits*1.3)continue;float from=z.x<.5?along:1.-along;float L=(.03+.42*z.y*z.y*z.y)/len*uSize*.6;float w_=(.0006+.0014*splits)*sqrt(sat(1.-from/L));float dist=abs((fy-.12-.76*z.z)*wide+.0035*gn(vec2(u.x,z.z),ivec2(24,7),53)+.001*gn(vec2(u.x,z.z),ivec2(130,7),55));split=max(split,step(from,L)*(1.-smoothstep(w_*.45,w_+.0003,dist)));}}
 float nail=0.;float head=0.;if(nails>.01){vec2 a=vec2(ex-.022,(abs(fy-.5)-.27)*wide);float l=length(a);nail=(1.-smoothstep(.0034,.0042,l))*step(r1(ivec2(two?7:3,id.y),41),.35+nails);head=nail;}
 float stain=nails*exp(-length(vec2(ex-.022,(abs(fy-.5)-.27)*wide))*110.)*.6;
 col=mix(col,c_knot*.8,sat(split*.9+stain));float in_=edge;col*=mix(.16,1.,in_);col=mix(col,vec3(.16,.15,.145),head);
 s.col=col;s.metal=head*.85;s.h=mix(.05,.72+.12*(t.w-.5)*uneven*2.+.05*(1.-sq(fy*2.-1.))+grain*(.060*(w.ring-.4)+.045*w.fibre)-.05*w.pore*grain-.30*split,in_)-.035*head;
 s.rough=mix(.95,.63+.05*w.fibre-.06*w.ring+.10*w.pore,in_);s.rough=mix(s.rough,.5,head);s.ao=mix(.30,1.,smoothstep(-.001,.004,rim))*(1.-.5*split);
}
