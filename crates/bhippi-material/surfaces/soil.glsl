//! name: Earth
//! kind: ground
//! about: Dug or trodden earth: clods, crumbs, small stones in its own colour, thin roots and straw, damp places.
//! size: 1.0
//! deep: 0.035
//! lay: up
//! needs: stone_tools
//! set clods 0.5 0..1 Trodden flat or freshly dug
//! set stones 0.35 0..1 Small stones
//! set bits 0.25 0..1 Roots and straw
//! set damp 0.3 0..1 Dry or damp
//! color main #665748 The earth
//! color dark #3a312a Damp earth
//! color stone #857a6c Stones
//! color straw #87795f Straw and roots
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.55,3);vec4 b=f4(u,ivec2(19),5,.68,23);vec4 c=f4(u,ivec2(170),2,.9,41);
 Cel p=cell(u+.016*b.xy,ivec2(16),1.,11);vec4 r=r4(p.id,12);Cel q=cell(u+.0045*b.zw,ivec2(58),1.,13);vec4 k=r4(q.id,14);
 float big=sqrt(sat(1.-sq(p.f1*(1.25+.8*r.y))))*step(.35,r.x)*(.4+.6*r.z);float crumb=sqrt(sat(1.-sq(q.f1*(1.2+.9*k.y))))*step(.30,k.x)*(.35+.65*k.z);
 float h=.26+.09*a.x+.055*b.x+.025*c.x+clods*(.36*big*(1.+.35*b.y)+.16*crumb)+(1.-clods)*.075*crumb*(.6+.5*a.w);
 float wet=damp*smoothstep(-.4,.9,a.y+.25*b.z-1.6*(h-.42));vec3 col=mix(c_main,c_dark,wet);col*=1.+.13*b.w+.15*c.y+.13*(k.w-.5)+.14*(r.w-.5)*clods+.10*a.z;col=mix(col,col*vec3(1.10,1.,.88),sat(.5+a.w));col*=1.+.22*(sat(c.z-.35)-sat(-c.z-.35));col*=mix(.72,1.08,smoothstep(.18,.62,h));
 float ro=mix(.96,.62,wet);
 float d=0.;vec4 z=vec4(0);if(stones>.01){for(int i=0;i<2;i++){ivec2 n=ivec2(i==0?15:41);Cel t=cell(u+vec2(.37,.13)*float(i)+.0035*b.xy,n,1.,31+i);vec4 e=r4(t.id,33+i);float big_=(.12+.26*e.y*e.y)*step(e.x,stones*(i==0?.45:.62));float w=atan(t.to.y,t.to.x)+e.z*6.28;float x=sat(1.-t.f1*(1.+.16*sin(w*2.)+.09*sin(w*5.+e.w*9.)+.10*b.y)/max(big_,1e-3));float y=smoothstep(.0,.16,x);if(y>d){d=y;z=vec4(e.zw,x,i==0?1.:.45);}}
  vec3 st=mix(c_stone,mix(c_main,c_stone,.4)*vec3(1.04,.98,.92),z.x)*(.66+.50*z.y)*(1.+.12*c.w+.10*b.x);st=over(st,c_main,.45*smoothstep(-.1,.7,b.z)+.7*(1.-smoothstep(.1,.5,z.z)));col=mix(col,st,d);h=mix(h,h+(.05+.15*sqrt(sat(z.z)))*z.w,d);ro=mix(ro,.80,d);}
 if(bits>.01){for(int i=0;i<3;i++){vec4 w=strand(u+vec2(.33,.17)*float(i),ivec2(i==0?7:13),i==0?1.2:.7,i==0?.012:.015,.3,6.28,1.6,51+i*5);if(w.x>0.&&w.w<bits*.7){float l=.30+.35*w.x;if(l>h-.12){col=c_straw*(.45+.55*w.x)*(1.-.4*abs(w.z));h=max(h,l*.5+h*.5+.03);ro=.8;}}}}
 s.col=col;s.h=sat(h);s.rough=ro;s.ao=mix(.62,1.,smoothstep(.12,.45,h));s.spec=.8;
}
