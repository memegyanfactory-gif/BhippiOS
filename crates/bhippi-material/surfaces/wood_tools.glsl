// Wood as it is sawn along the trunk. The rings come out as fine lines, three
// to six millimetres from one to the next; where the saw went through the heart
// they open into long arches. `u.x` runs along the grain, `rings` is how many
// lie over one tile. Gives the ring (0 pale spring, 1 dark summer), fibres,
// pores, knots, slow tone, rays.
struct Wood{float ring;float fibre;float pore;float knot;float tone;float ray;float bark;};
Wood wood(vec2 u,int rings,float wild,float knots,float pores,float fine,int s){
 Wood w;float R=float(rings);
 // A stretched field: its lines of one height are the rings.
 float f0=.62*gn(u,ivec2(1,2),s+3)+.30*gn(u+vec2(.31,.17),ivec2(2,3),s+5)+.10*gn(u,ivec2(3,7),s+7);
 float t=R*(u.y+wild*.34*f0)+.55*gn(u,ivec2(6,24),s+9)+.22*gn(u,ivec2(17,70),s+10);
 // Knots: branches that the board was cut through. The rings go round them.
 vec2 p=u*vec2(3,5);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);w.knot=0.;w.bark=0.;float ringK=0.;float push=0.;float rough_=gn(u+.13,ivec2(26,31),s+13)+.5*gn(u,ivec2(71,83),s+14);
 if(knots>0.){for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec4 r=r4(wr(c+g,ivec2(3,5)),s+11);if(r.z<knots){vec2 d=(f-vec2(g)-.25-.5*r.xy)/vec2(3,5)*vec2(.72,1.);float big=mix(.007,.021,r.w*r.w);float l=length(d)/big*(1.+.16*rough_);
  push+=sign(d.y)*exp(-l*l*.085)*big*R*1.15*smoothstep(0.,.8,l);float k=1.-smoothstep(.86,1.02,l);if(k>w.knot){w.knot=k;ringK=sq(.5+.5*sin(l*mix(13.,24.,r.x)+1.6*rough_));}w.bark=max(w.bark,smoothstep(.84,.97,l)*(1.-smoothstep(1.0,1.16,l)));}}}}
 t-=push;
 float r=fract(t);float nr=floor(t);float soft_=.16;float mine=r1(ivec2(int(nr),3),s+19);w.ring=sq(smoothstep(0.,.86,r))*(1.-smoothstep(1.-soft_,1.,r));w.ring*=.45+.75*mine;
 w.ring=mix(w.ring,ringK,w.knot);
 // Fibres: thin long lines, no two alike.
 float bow=.6*wild*f0;vec2 q=vec2(u.x,u.y+wild*.20*f0);
 w.fibre=.55*gn(q,ivec2(9,170),s+23)+.50*gn(q,ivec2(15,330),s+29)+.42*gn(q,ivec2(26,620),s+31);w.fibre*=fine;
 // Pores: hair-thin dashes, most of them in the spring wood.
 w.pore=0.;if(pores>0.){for(int k=0;k<2;k++){ivec2 n=k==0?ivec2(64,300):ivec2(110,520);vec2 e=q*vec2(n);float line=floor(e.y);e.x+=97.*r1(ivec2(k,((int(line)%n.y)+n.y)%n.y),s+61);ivec2 i=ivec2(floor(e));vec2 l=e-vec2(i);vec4 z=r4(wr(i,n),s+37+k);float has=step(z.x,pores*mix(1.1,.22,smoothstep(.10,.60,r)));
  float a=abs(l.x-.5)*2./(.30+.65*z.w);float b=abs(l.y-.5-(z.y-.5)*.5)*2.;w.pore=max(w.pore,has*(1.-smoothstep(.45,1.,a))*(1.-smoothstep(.15,.80,b))*(.35+.65*z.z));}}
 w.pore*=1.-w.knot;
 // Stripes and clouds of tone, wide and slow.
 w.tone=.55*fbm(u,ivec2(1,5),4,.6,s+41)+.45*gn(q,ivec2(1,23),s+42);
 // Rays, cut along: short bright flecks right across the grain.
 float fl=vn(u+vec2(.004*gn(u,ivec2(9,30),s+44),0),ivec2(130,34),s+43)*.55+.55*vn(u,ivec2(210,90),s+47);w.ray=smoothstep(.66,.86,fl)*smoothstep(-.3,.5,gn(u,ivec2(3,9),s+49));
 return w;}
