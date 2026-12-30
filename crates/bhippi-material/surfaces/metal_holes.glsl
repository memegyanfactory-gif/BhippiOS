//! name: Holes and wires
//! kind: metals
//! about: Sheet with punched holes, woven wire, a welded grid, stretched metal. What is not there can be looked through.
//! size: 0.12
//! deep: 0.0022
//! lay: up
//! set shape 0 0..3 0 round holes, 1 woven wire, 2 welded grid, 3 stretched metal
//! set count 0.4 0..1 How many over the tile
//! set open_ 0.5 0..1 How big the holes are
//! set polish 0.55 0..1 Dull or bright
//! color main #bfc1c4 The metal
//! color back #0c0d0e What lies behind the holes
//! set through 1 0..1 Holes to look through (1), or dark ones (0)
void surface(vec2 u,inout Surf s){
 int kind=int(shape+.5);int n=int(mix(6.,30.,count)+.5)*2;float fine=fbm(u,ivec2(90),3,.8,7);float slow=fbm(u,ivec2(3),4,.6,5);float in_=1.;float h=.7;float edge=1.;
 if(kind==0){vec2 p=u*vec2(float(n)*.5,float(n)*.5);float r=mix(.18,.44,open_);float best=9.;for(int k=0;k<2;k++){vec2 q=fract(p+.5*float(k))-.5;best=min(best,length(q));}float R=r*.70;in_=smoothstep(R-.012,R+.012,best);h=.62+.22*smoothstep(R,R+.10,best);}
 else if(kind==1){vec2 p=u*float(n);ivec2 c=ivec2(floor(p));vec2 f=fract(p)-.5;float w=mix(.44,.16,open_);bool over=((c.x+c.y)&1)==0;float a=abs(f.x);float b=abs(f.y);float ha=a<w?sqrt(1.-sq(a/w)):-1.;float hb=b<w?sqrt(1.-sq(b/w)):-1.;float bow=cos(f.y*3.14159);float bow2=cos(f.x*3.14159);float za=ha<0.?-1.:.5+(over?.24:-.24)*bow+.22*ha;float zb=hb<0.?-1.:.5+(over?-.24:.24)*bow2+.22*hb;h=max(za,zb);in_=h>0.?1.:0.;h=max(h,0.);fine+=.4*gn(za>zb?u.yx:u,ivec2(6,240),9);}
 else if(kind==2){vec2 p=u*float(n/2);vec2 f=abs(fract(p)-.5);float w=mix(.22,.06,open_);float a=.5-f.x;float b=.5-f.y;float ha=a<w?sqrt(1.-sq(a/w)):-1.;float hb=b<w?sqrt(1.-sq(b/w)):-1.;h=max(ha<0.?-1.:.30+.40*ha,hb<0.?-1.:.50+.45*hb);float weld=exp(-(a*a+b*b)/(w*w*1.1));in_=h>0.?1.:0.;h=max(h,0.)+.06*weld*fine;}
 else{vec2 p=u*vec2(float(n)*.5,float(n));int row=int(floor(p.y));float x=p.x+.5*float(row&1);vec2 f=vec2(fract(x),fract(p.y));float w=mix(.40,.13,open_);float a=abs(f.x-.5);float d1=abs(f.y-(1.-2.*a))*.70;float lead=2.*a-.0;d1=min(d1,9.);in_=smoothstep(w,w-.05,d1);float lean=f.y-(1.-2.*a);h=.35+.55*sat(.5+lean/w*.45)*in_;}
 float hair=scratch(u,ivec2(6),.9,.006,.3,3.,19);
 s.metal=in_;s.col=mix(c_back,c_main*(1.+.05*slow+.04*fine),in_);s.h=h*mix(.0,1.,in_)-.02*hair;s.rough=mix(.9,mix(.55,.16,polish)+.07*slow+.04*fine+.08*hair,in_);s.alpha=mix(1.,in_,through);s.ao=mix(.2,1.,in_);
}
