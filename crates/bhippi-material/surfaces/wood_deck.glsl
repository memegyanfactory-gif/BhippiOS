//! name: Grooved boards
//! kind: woods
//! about: Terrace boards with grooves along them, screws, and open joints.
//! size: 1.16
//! deep: 0.009
//! lay: up
//! needs wood_tools
//! set boards 0.35 0..1 How many boards
//! set grooves 0.5 0..1 How many grooves to a board
//! set uneven 0.4 0..1 How different the boards are
//! set grey 0.45 0..1 Greyed by sun and rain
//! set screws 0.8 0..1 Screws
//! color light #a87f55 Pale wood
//! color dark #6b4527 Dark rings
//! color grey #8f887c Weathered
void surface(vec2 u,inout Surf s){
 int n=int(mix(5.,13.,boards)+.5);float y=u.y*float(n);int row=int(floor(y));float fy=y-floor(y);ivec2 id=wr(ivec2(0,row),ivec2(1,n));vec4 r=r4(id,5);float wide=uSize/float(n);
 float ey=min(fy,1.-fy)*wide;float along=fract(u.x+r.x);float ex=min(along,1.-along)*uSize;float rim=min(ex,ey)-.0028+.0006*gn(u,ivec2(30,n*3),7);float in_=smoothstep(-.0004,.0032,rim);
 float g=floor(mix(5.,11.,grooves)+.5);float fl=smoothstep(.05,.075,fy)*smoothstep(.95,.925,fy);float t=abs(fract(fy*g*1.08-.04)-.5)*2.;float rib=mix(1.,smoothstep(.24,.50,t),fl);
 vec2 q=vec2(u.x+r.y,r.z+(fy-.5)*wide/uSize);Wood w=wood(q,230,.5,.2,.35,1.,21);float tone=(r.w-.5)*uneven;vec3 col=mix(c_light,c_dark,sat(.22+.45*w.ring+.25*w.tone+.13*w.fibre+.5*tone));col=mix(col,c_dark*.55,sat(w.knot*.7+w.bark*.5));
 float sun=grey*(.55+.45*smoothstep(-.6,.6,fbm(u,ivec2(3),5,.6,23)))*mix(.7,1.,rib);col=mix(col,c_grey*(1.+.12*w.fibre-.22*w.ring),sat(sun));col*=1.+.35*tone;
 vec2 a=vec2(abs(ex-.028),(abs(fy-.5)-.27)*wide);float l=length(a);float head=screws>.01?(1.-smoothstep(.0036,.0043,l)):0.;float star=head*(1.-smoothstep(.0014,.0021,max(min(abs(a.x),abs(a.y)),length(a)-.0024)));
 col*=mix(.55,1.,rib);col*=mix(.10,1.,in_);col=mix(col,vec3(.36,.355,.35)*(1.-.6*star),head);s.metal=head;
 s.col=col;s.h=mix(.0,.80+.05*(r.y-.5)-.20*(1.-rib)+.045*(w.ring-.4)+.035*w.fibre,in_)-.10*head-.06*star;s.rough=mix(.95,.74-.05*w.ring+.04*w.fibre,in_);s.rough=mix(s.rough,.36,head);s.ao=mix(.2,1.,smoothstep(-.001,.004,rim))*mix(.75,1.,rib);
}
