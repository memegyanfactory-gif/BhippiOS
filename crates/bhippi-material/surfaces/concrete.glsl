//! name: Concrete
//! kind: masonry
//! about: Poured concrete: clouds of damp, a few air holes, runs of water, cracks, and the marks of its mould.
//! size: 2.0
//! deep: 0.005
//! lay: up
//! needs: stone_tools
//! set holes 0.35 0..1 Air holes
//! set cracks_ 0.0 0..1 Cracks
//! set boards 0.0 0..1 Marks of a mould of boards
//! set panels 0.0 0..1 Seams and tie holes of big panels
//! set stains 0.5 0..1 Clouds of damp and dirt
//! set runs 0.35 0..1 Dirt run down
//! set sand 0.4 0..1 Rough, sandy face
//! set polish 0.0 0..1 Ground smooth
//! color main #96928a The concrete
//! color dark #67635c Damp places
//! color light #b0aca3 Pale places
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(2),6,.58,3);vec4 b=f4(u,ivec2(13),5,.64,23);vec4 c=f4(u,ivec2(200),2,.85,41);vec4 v=g4(u+vec2(.02*a.z,0),ivec2(24,1),61)+.6*g4(u+vec2(.01*b.z,0),ivec2(70,2),63);
 float hole=0.;float deep_=0.;if(holes>.01){vec2 q=u+.0032*b.xy+.0007*c.xy;float some=.5+.5*smoothstep(-.5,.5,a.w);deep_=max(spots(q,ivec2(34),.075*holes*some,.10,15),max(.8*spots(q+.37,ivec2(80),.10*holes*some,.10,17),.6*spots(q+.71,ivec2(170),.16*holes*some,.2,19)));hole=smoothstep(.06,.30,deep_);}
 float cr=0.;if(cracks_>.01)cr=max(rift(u,ivec2(2,3),.0065,.30+.45*cracks_,71),.55*rift(u+.31,ivec2(7),.010,.55*cracks_,73));
 float mark=0.;float tone=0.;if(boards>.01){float y=u.y*16.+.05*a.y;float id=floor(y);float f=y-id;vec4 r=r4(ivec2(3,int(id)),25);float e=min(f,1.-f);float grain=fbm(vec2(u.x+r.x,u.y+.0012*b.x),ivec2(2,170),3,.75,27);tone=boards*(.20*(r.y-.5)+.09*grain);mark=boards*(.34*(r.z-.5)+.13*grain-.55*(1.-smoothstep(0.,.045,e))*step(.3,r.w)+.40*(1.-smoothstep(0.,.03,abs(e-.02)))*step(r.w,.3));}
 if(panels>.01){vec2 p=u*vec2(1,2);vec2 f=fract(p);vec2 e=min(f,1.-f)*uSize/vec2(1,2);float seam=1.-smoothstep(.0022,.0065,min(e.x,e.y)+.0010*b.x);vec2 t=(abs(f-.5)-vec2(.27,.26))*uSize/vec2(1,2);float l=length(t);float tie=1.-smoothstep(.0145,.0170,l+.0006*b.x);mark-=panels*(.55*seam+1.1*tie);tone-=panels*(.22*seam+.55*tie+.16*(1.-smoothstep(.016,.045,l+.005*b.y))*(1.-tie));tone+=panels*.12*(r1(wr(ivec2(floor(p)),ivec2(1,2)),29)-.5);}
 float t=.5+.46*a.x+.26*b.x+.05*c.x;vec3 col=mix(mix(c_dark,c_main,smoothstep(-.05,.48,t)),c_light,smoothstep(.55,1.05,t));col=mix(c_main,col,stains);col*=mix(vec3(1),vec3(1.05,1.,.92),stains*smoothstep(0.,1.,a.y+.3*b.w));
 col*=1.+tone+.05*b.y+.05*c.y+.13*(sat(c.z-.35)-sat(-c.z-.35));col*=1.-.42*runs*smoothstep(.15,1.2,v.x+.5*a.z)*(.7+.3*b.z);col=over(col,c_light*1.08,.5*runs*smoothstep(.75,1.5,v.y+.3*a.w));col=over(col,c_dark*.55,.42*hole+.75*cr);
 s.col=col;s.h=.74+(1.-polish)*(.045*a.x+.040*b.x+.040*c.x*sand+.05*sand*b.w)+.20*mark-.36*smoothstep(0.,.8,deep_)-.35*cr;s.rough=mix(.88,.34,polish)+.05*b.x-.05*a.x*(1.+polish)+.03*c.w;s.ao=1.-.35*hole-.35*cr;
}
