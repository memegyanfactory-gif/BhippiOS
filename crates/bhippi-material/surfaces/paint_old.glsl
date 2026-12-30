//! name: Old cracked paint
//! kind: paints
//! about: Paint that has dried out: cracked like a dry lake, curled at the edges, fallen off in places.
//! size: 0.5
//! deep: 0.0011
//! set cracks_ 0.65 0..1 How far it is cracked
//! set chips 0.4 0..1 How much has fallen off
//! set curl 0.5 0..1 How far the edges lift
//! set shine 0.25 0..1 Matt to gloss
//! set dirt 0.4 0..1 Dirt in the cracks
//! color main #4d7f86 The paint
//! color dirt #2a241d The dirt
void surface(vec2 u,inout Surf s){
 vec2 q=bend(u,ivec2(16,9),4,.55,3);Cel a=cel(q,ivec2(22,10),.95,5);Cel b=cel(bend(u,ivec2(40),3,.4,7),ivec2(52,34),.95,9);
 float grown=fb(u,ivec2(3),4,.55,11);float w=mix(.02,.075,cracks_)*(.4+1.1*grown);float open_=1.-smoothstep(w*.4,w,a.edge);
 float small=(1.-smoothstep(.02,.06,b.edge))*smoothstep(.45,.75,grown+.4*cracks_-.2);
 float some=step(.02,cracks_);open_*=some;small*=some*cracks_;
 float field=fbm(u,ivec2(3,4),5,.6,21);float bit=r1(a.id,23);float bit2=r1(b.id,29);
 float gone=smoothstep(.0,.05,chips*1.5-.62-.55*bit-.25*bit2+.62*field);gone=max(gone,step(.001,chips)*smoothstep(.55,.9,open_)*smoothstep(.35,.6,chips+.4*field));
 float rise=curl*pow(sat(1.-a.edge*4.2),2.)*(.35+.9*bit);float fine=fbm(u,ivec2(90),3,.7,31);
 s.alpha=1.-gone;s.h=.40+.42*rise-.38*open_-.18*small+.02*fine;
 vec3 col=c_main*(1.+.10*(bit-.5)+.10*field+.05*fine);col=mix(col,c_dirt,sat(dirt*(.75*open_+.45*small+.22*smoothstep(.2,.9,field))));
 s.col=col;s.rough=mix(.86,.22,shine)+.10*open_+.04*fine;s.ao=1.-.55*open_;
}
