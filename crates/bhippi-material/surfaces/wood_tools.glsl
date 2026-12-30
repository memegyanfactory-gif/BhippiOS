// Wood as it is sawn along the trunk. The rings come out as lines and long
// arches: the places of one height in a stretched field. `u.x` runs along the
// grain. Gives the ring (0 pale spring, 1 dark summer), fibres, pores, knots.
struct Wood{float ring;float fibre;float pore;float knot;float tone;float ray;};
Wood wood(vec2 u,int rings,float wild,float knots,float pores,float fine,int s){
 Wood w;vec2 q=u+vec2(0,.010*fbm(u,ivec2(3,2),3,.5,s));
 float t=float(rings)*q.y+wild*(2.4*gn(u,ivec2(1,2),s+3)+1.1*gn(u,ivec2(2,4),s+5)+.35*gn(u,ivec2(5,9),s+7));
 // Knots: branches that the board was cut through. The rings go round them.
 vec2 p=u*vec2(2,5);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);w.knot=0.;float ringK=0.;
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec4 r=r4(wr(c+g,ivec2(2,5)),s+11);if(r.z<knots){vec2 d=(f-vec2(g)-.3-.4*r.xy)*vec2(.62,.40)*mix(5.,2.4,r.w);float l=length(d*vec2(1.,1.))+.05*gn(u,ivec2(18),s+13);
  t+=2.6*exp(-l*l*1.7);float k=1.-smoothstep(.20,.36,l);if(k>w.knot){w.knot=k;ringK=.5+.5*sin(l*70.);}}}}
 float r=fract(t);float soft_=.10+.10*vn(u,ivec2(7,31),s+17);w.ring=smoothstep(0.,.72,r)*(1.-smoothstep(1.-soft_,1.,r));w.ring*=.55+.6*r1(ivec2(int(floor(t)),3),s+19);
 w.ring=mix(w.ring,.55+.45*ringK,w.knot);
 w.fibre=.5*gn(q,ivec2(5,190),s+23)+.4*gn(q,ivec2(11,370),s+29)+.35*gn(q,ivec2(22,500),s+31);w.fibre*=fine;
 // Pores: short dark dashes, most of them in the spring wood.
 w.pore=0.;if(pores>0.){for(int k=0;k<2;k++){ivec2 n=k==0?ivec2(34,240):ivec2(58,390);vec2 e=q*vec2(n);float line=floor(e.y);e.x+=29.*r1(ivec2(k,((int(line)%n.y)+n.y)%n.y),s+61);ivec2 i=ivec2(floor(e));vec2 l=e-vec2(i);vec4 z=r4(wr(i,n),s+37+k);float has=step(z.x,pores*mix(1.25,.30,smoothstep(.05,.55,r)));
  float a=abs(l.x-.5)*2./(.35+.65*z.w);float b=abs(l.y-.5-(z.y-.5)*.4)*2.;w.pore=max(w.pore,has*(1.-smoothstep(.55,1.,a))*(1.-smoothstep(.25,.75,b))*(.5+.5*z.z));}}
 w.tone=fbm(u,ivec2(2,5),4,.55,s+41);
 w.ray=smoothstep(.62,.95,vn(u+vec2(.01*w.tone,0),ivec2(46,60),s+43)*.6+.5*vn(u,ivec2(90,170),s+47));
 return w;}
