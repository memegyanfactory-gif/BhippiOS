//! name: Crust and dough
//! kind: food
//! about: Baked dough: bread crust with blisters and cracks, biscuits with holes pricked in.
//! size: 0.2
//! deep: 0.004
//! needs cloth_tools
//! set baked 0.5 0..1 Pale to dark
//! set blisters 0.5 0..1 Small blisters
//! set cracks_ 0.4 0..1 Split open
//! set crumbly 0.4 0..1 Rough crumb on top
//! set pricks 0 0..24 Holes pricked in, across a tile (biscuit; 0 none)
//! set sugar 0.0 0..1 Sugar or salt on it
//! set flour 0.0 0..1 Dusted with flour
//! set shine 0.3 0..1 Dry, or brushed with egg
//! color main #a8692f The crust
//! color dark #4f2a12 Burnt places
//! color pale #d9b27a Hardly baked, in cracks
//! color white #ece6da Flour and sugar
//! look scatter=0.12 scatter_color=1,0.6,0.3
void surface(vec2 u,inout Surf s){
 float slow=fbm(bend(u,ivec2(3),3+Z0,.6,3),ivec2(3),5+Z0,.6,5);float mid=fbm(u,ivec2(18),4+Z0,.62,7);float fine=fbm(u,ivec2(120),3+Z0,.75,9);float mic=fbm(u,ivec2(380),2+Z0,.8,11);
 float bl=blisters*max(smoothstep(0.,.9,spots(bend(u,ivec2(20),2+Z0,.5,13),ivec2(34),.55,.18,15)),.7*smoothstep(0.,.9,spots(u+.3,ivec2(70),.5,.3,17)));
 float cr=0.;float in_=0.;if(cracks_>.01){vec2 q=bend(u,ivec2(9),4+Z0,.7,19);Cel c=cell_(q,ivec2(6,7),1.,21);float w=.02+.12*cracks_*sat(.35+.9*fb(u,ivec2(5),3+Z0,.5,23)-.35);cr=1.-smoothstep(w*.45,w,c.edge+.035*fine);cr*=step(.03,w);Cel d=cell_(bend(u,ivec2(26),3+Z0,.7,25),ivec2(24),1.,27);in_=(1.-smoothstep(.0,.06,d.edge))*smoothstep(.0,.6,mid+.2)*cracks_*.35;}
 float pr=0.;float ring=0.;if(pricks>.5){vec2 p=u*float(int(pricks+.5));vec2 f=fract(p)-.5;ivec2 id=wr(ivec2(floor(p)),ivec2(int(pricks+.5)));f+=(r2(id,29)-.5)*.10;float d=length(f*(1.+.12*mid));pr=1.-smoothstep(.055,.085,d);ring=exp(-sq((d-.12)*13.));}
 float t=baked+.34*slow+.16*mid+.22*bl+.10*ring-.25*pr+.06*fine;vec3 c=ramp4(c_pale,mix(c_pale,c_main,.55),c_main,c_dark,sat(t));c*=1.+.10*fine+.10*mic;vec3 crumb=c_pale*(1.12+.16*fine+.12*mic);c=mix(c,crumb,sat(cr*.95));c=mix(c,c_dark,.35*in_);c=mix(c,c_dark*.55,pr*.8);
 float h=.46+.14*slow+.10*mid+.15*bl+crumbly*(.09*fine+.05*mic)-.40*cr*(1.-.25*(mid+.5))-.10*in_-.46*pr+.05*ring;float ro=mix(.88,.42,shine)+.10*fine*crumbly+.25*cr;
 if(flour>.01){float k=sat(flour*1.5*smoothstep(.25,.75,h+.18*fine+.22*slow)-.12*mic-cr*.6);c=mix(c,c_white*(1.+.05*mic),k*.85);ro=mix(ro,.96,k);h+=.015*k;}
 if(sugar>.01){Cel g=cell_(u,ivec2(110),1.,31);vec4 r=r4(g.id,33);float k=step(1.-.42*sugar,r.x)*(1.-smoothstep(.24,.36,g.f1+.10*(r.y-.5)))*(1.-pr);c=mix(c,c_white*(.80+.3*r.z),k*.8);h+=.09*k*(1.-g.f1);ro=mix(ro,.22,k);}
 s.col=c;s.h=sat(h);s.rough=ro;s.ao=1.-.3*max(cr*.6,pr);
}
