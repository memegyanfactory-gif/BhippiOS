//! name: Paving
//! kind: masonry
//! about: Slabs or paving stones of concrete laid in sand: in rows, as a bond or as a herringbone, with worn edges, stains and old chewing gum.
//! size: 1.6
//! deep: 0.009
//! lay: up
//! needs: stone_tools
//! set pattern 0.0 0..1 Slabs (0), a bond (0.5) or a herringbone (1)
//! set joint 0.4 0..1 How wide the joints are
//! set worn 0.5 0..1 Chipped edges, some sunk
//! set tones 0.35 0..1 How different they are
//! set stains 0.5 0..1 Stains and gum
//! set grit 0.5 0..1 Stones show in the face
//! color main #8f8b84 The slabs
//! color second #7a7168 Other slabs
//! color sand #6d6354 In the joints
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.57,3);vec4 b=f4(u,ivec2(24),4,.64,23);vec4 c=f4(u,ivec2(230),2,.9,41);vec2 q=u+.0006*b.xy;vec2 in_;vec2 size;ivec2 id;
 if(pattern<.25){ivec2 n=ivec2(4);vec2 p=q*vec2(n);id=wr(ivec2(floor(p)),n);size=vec2(uSize/4.);in_=(fract(p)-.5)*size;}
 else if(pattern<.75){ivec2 n=ivec2(8,16);vec2 p=q*vec2(n);p.x+=.5*mod(floor(p.y),2.);id=wr(ivec2(floor(p)),n);size=uSize/vec2(n);in_=(fract(p)-.5)*size;}
 else{// Every stone is two squares long; which two belong together repeats after four.
  float m=16.;vec2 p=q*m;ivec2 g=ivec2(floor(p));vec2 f=p-vec2(g);int z=((g.x+g.y)%4+4)%4;float w=uSize/m;if(z<2){size=vec2(2.*w,w);id=g-ivec2(z,0);in_=(f+vec2(z,0)-vec2(1.,.5))*w;}else{size=vec2(w,2.*w);int o=((g.x-g.y)%4+4)%4;o=(o==1||o==2)?0:1;o=z==2?0:1;id=g-ivec2(0,o)+ivec2(0,0);in_=(f+vec2(0,o)-vec2(.5,1.))*w;}id=wr(id,ivec2(16));}
 vec4 r=r4(id,13);vec4 k=r4(id,15);float small=pattern<.25?0.:1.;float g=mix(.0015,.0050,joint);vec2 o=abs(in_)-.5*size+g+.004;float d=.004-length(max(o,0.))-min(max(o.x,o.y),0.);d-=worn*(.007*smoothstep(.45,1.2,b.z+.4*a.z)+.0008*c.x);float on=smoothstep(-.0004,.0012,d);float edge=1.-smoothstep(0.,mix(.004,.009,small),d);
 vec3 col=mix(c_main,c_second,sat(tones*(r.x*1.5-.3)));col*=1.+tones*.32*(r.y-.5)+.07*b.x+.07*a.x+.06*c.y;float stone=smoothstep(.30,.9,c.z)-.8*smoothstep(.30,.9,-c.z);col*=1.+.34*grit*stone;col=over(col,col*1.18,.6*edge);
 float dirt=stains*smoothstep(-.05,1.1,a.y+.35*b.y);col*=1.-.42*dirt;float gum=0.;if(stains>.01){vec2 p=u*11.;ivec2 i=ivec2(floor(p));vec4 e=r4(wr(i,ivec2(11)),31);float l=length(fract(p)-.5-(e.xy-.5)*.6+.03*b.xy);gum=step(e.z,.30*stains)*(1.-smoothstep(.07+.06*e.w,.09+.07*e.w,l));col=over(col,mix(vec3(.05),c_main*1.1,step(.75,e.w)),.55*gum);}
 vec3 j=c_sand*(1.+.22*c.x+.18*b.y);float h=.74+worn*(.09*(r.z-.5)+dot(in_/size,k.xy-.5)*.16)+.020*b.x+.028*c.x*(.4+grit)+.02*stone*grit-.16*edge*edge+.04*gum;float low=.24+.08*b.y+.05*c.y;
 s.col=mix(j,col,on);s.h=mix(low,h,on);s.rough=mix(.95,.83+.05*c.x-.05*dirt-.12*gum,on);s.ao=mix(.62,1.,smoothstep(-.004,.003,d));
}
