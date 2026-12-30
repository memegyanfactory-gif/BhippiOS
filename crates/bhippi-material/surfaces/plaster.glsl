//! name: Plaster
//! kind: masonry
//! about: Plaster on a wall: smooth, thrown on rough or drawn with the trowel; a coat of paint that comes off, and holes down to what is under it.
//! size: 1.6
//! deep: 0.006
//! lay: up
//! needs: stone_tools
//! set rough_cast 0.2 0..1 Grain thrown on the wall
//! set trowel 0.35 0..1 Strokes of the trowel
//! set cracks_ 0.15 0..1 Fine cracks
//! set stains 0.4 0..1 Dirt, damp and mould
//! set peel 0.0 0..1 Paint come off
//! set gone 0.0 0..1 Fallen off down to what is under it
//! set straw 0.0 0..1 Chopped straw in it, as in a mud wall
//! color main #cdc6b8 The paint
//! color under #a69c8a The plaster under it
//! color dark #6f6350 Dirt
//! color straw #a08a5f Straw
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(2,3),6,.60,3);vec4 b=f4(u,ivec2(15),5,.64,23);vec4 c=f4(u,ivec2(180),2,.85,41);vec4 v=g4(u+vec2(.015*b.z,0),ivec2(20,1),61)+.6*g4(u,ivec2(64,2),63);
 float grain=0.;if(rough_cast>.01){Cel g=cell(u+.0016*b.xy,ivec2(150),1.,11);vec4 r=r4(g.id,17);grain=sqrt(sat(1.-sq(g.f1*(1.10+2.2*r.x*r.x))))*(.15+.85*r.y);g=cell(u+.37+.0008*b.zw,ivec2(310),1.,13);r=r4(g.id,19);grain=max(grain,.62*sqrt(sat(1.-sq(g.f1*(1.10+1.8*r.x))))*(.2+.8*r.y))+.10*c.z;}
 // The trowel: long flat strokes that lie over each other.
 vec4 t=broken(u+.012*a.xy,ivec2(5,7),.95,26.,.8,.35,21);float line=fbm(rot(t.z*6.28)*u,ivec2(3,90),2,.7,int(t.w*7.)+25);float stroke=trowel*(.16*t.x+.035*smoothstep(.35,1.,t.y)+.035*line);
 float cr=0.;if(cracks_>.01)cr=max(rift(u,ivec2(3,2),.0060,.20+.5*cracks_,71),.6*rift(u+.3,ivec2(8),.011,.65*cracks_,73));
 float damp=stains*smoothstep(-.15,1.1,a.x+.30*b.x);float run=stains*smoothstep(.25,1.3,v.x+.45*a.y);
 float f=a.z+.30*b.z+.06*c.z;if(peel>.005){Cel g=cell(u+.007*b.xy+.0010*c.xy,ivec2(26),1.,31);Cel m=cell(u+.3+.003*b.zw,ivec2(71),1.,33);f=.62*a.z+.95*(r1(g.id,32)-.5)+.45*(r1(m.id,34)-.5)+.12*b.z+.03*c.z;}float bare=peel<.005?0.:smoothstep(0.,.035,f*.55+peel*1.15-.62);float open_=gone<.005?0.:smoothstep(0.,.030,a.w*.55+.17*b.w+.03*c.w+gone*1.2-.68);float near_=gone<.005?0.:smoothstep(-.22,0.,a.w*.55+.17*b.w+gone*1.2-.68);
 float lip=bare*(1.-smoothstep(.0,.16,f*.55+peel*1.15-.62-.02));vec3 top=c_main*(1.+.05*a.y+.045*b.y+.035*c.y);vec3 low=c_under*(1.+.12*b.x+.12*c.x+.10*a.y)*(1.+.16*(sat(c.z-.3)-sat(-c.z-.3)));vec3 col=mix(top,low,max(bare,.55*near_*(1.-bare)*smoothstep(-.2,.6,b.y)));
 col*=1.-.38*lip;col=over(col,c_dark,.62*damp*(.75+.35*b.w)+.45*run);col=over(col,vec3(.045,.043,.032),stains*.55*smoothstep(.55,1.2,a.x+.55*b.w+.25*c.w));col=over(col,c_dark*.35,.75*cr);
 float hay=0.;if(straw>.01){vec4 q=strand(u+.002*b.xy,ivec2(26),1.35,.050,.6,6.28,.5,81);vec4 w=strand(u+.37,ivec2(40),1.2,.060,.2,6.28,.4,83);hay=straw*max(step(.62,q.w)*step(.02,q.x)*(1.-q.z*q.z),.9*step(.60,w.w)*step(.02,w.x)*(1.-w.z*w.z));hay*=smoothstep(-.9,.1,a.y+.4*b.y);col=over(col,c_straw*(.70+.5*q.w)*(1.+.12*c.x),.85*smoothstep(.05,.5,hay));}
 s.col=col;s.h=.05*hay+.74+.045*a.x+.03*b.x+.012*c.x+.42*rough_cast*(grain-.3)+stroke-.17*bare+.02*bare*(b.x+c.x)-.30*cr-.45*open_;s.rough=mix(.80,.94,max(bare,rough_cast))+.05*b.w-.06*damp;s.ao=1.-.4*cr;s.alpha=1.-open_;
}
