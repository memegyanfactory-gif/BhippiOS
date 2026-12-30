//! name: Concrete
//! kind: masonry
//! about: Poured concrete: clouds, air holes, hairline cracks, and the marks of its mould.
//! size: 2.0
//! deep: 0.0045
//! set holes 0.5 0..1 Air holes
//! set cracks_ 0.25 0..1 Hairline cracks
//! set boards 0.0 0..1 Marks of a board mould
//! set stains 0.45 0..1 Damp and dirt
//! set sand 0.5 0..1 Rough, sandy face
//! color main #9b9891 The concrete
//! color dark #6b6761 Damp places
//! color light #b9b6ae Pale places
void surface(vec2 u,inout Surf s){
 float slow=fbm(bend(u,ivec2(2),3,.5,3),ivec2(2),6,.58,5);float mid=fbm(u,ivec2(11),6,.66,7);float fine=fbm(u,ivec2(150),3,.8,9);float peb=fbm(u,ivec2(60),3,.6,11);
 float hole=0.;vec2 q=bend(u,ivec2(40),2,.35,13);hole=max(smoothstep(.12,.45,spots(q,ivec2(26),.30*holes,.08,15)),max(.85*smoothstep(.12,.5,spots(q+.37,ivec2(44),.50*holes,.15,17)),.7*smoothstep(.15,.6,spots(q+.71,ivec2(95),.45*holes,.25,19))));
 float cr=cracks_*cracks(u,ivec2(3),.012,.55*cracks_+.15,21);float cr2=cracks_*cracks(u+.4,ivec2(9),.016,.30*cracks_,23);
 float b=0.;float bt=0.;if(boards>.01){float y=u.y*14.;float id=floor(y);float f=fract(y);float k=r1(ivec2(3,int(id)),25);bt=k-.5;float e=min(f,1.-f);b=-(1.-smoothstep(.0,.035,e))*.6+.25*(k-.5)+.10*gn(vec2(u.x+k,u.y),ivec2(4,240),27)+.12*gn(vec2(u.x+k,u.y),ivec2(3,90),29);}
 float t=.5+.42*slow+.22*mid;vec3 col=mix(mix(c_dark,c_main,smoothstep(.02,.45,t)),c_light,smoothstep(.55,1.,t));col=mix(c_main,col,stains);col*=1.+.07*fine*sand+.05*peb+.07*mid+.10*bt*boards;col=mix(col,c_dark*.45,sat(.75*hole+.8*cr+.6*cr2));
 s.col=col;s.h=.70+.05*slow+.05*mid*sand+.030*fine*sand+.03*peb*sand+.22*b*boards-.42*hole-.35*cr-.22*cr2;s.rough=.84+.05*mid-.05*slow;s.ao=1.-.55*hole-.3*cr;
}
