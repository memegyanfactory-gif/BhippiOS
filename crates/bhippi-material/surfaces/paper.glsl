//! name: Paper and card
//! kind: paper
//! about: Pressed fibres: writing paper, kraft paper, old parchment, crumpled sheets.
//! size: 0.25
//! deep: 0.0012
//! set crumple 0.0 0..1 How far it was crumpled
//! set fibres 0.45 0..1 Fibres that show
//! set stains 0.15 0..1 Old stains
//! set tooth 0.4 0..1 Rough or smooth
//! color main #e9e3d3 The paper
//! color fibre #a99c80 Fibres and stains
void surface(vec2 u,inout Surf s){
 float fine=fbm(u,ivec2(180),3,.85,3);float cloud=fbm(u,ivec2(24),5,.72,5);float f=max(max(scratch(u,ivec2(22),.8,.020,.4,6.28,7),scratch(u+.3,ivec2(37),.8,.026,.4,6.28,9)),scratch(u+.6,ivec2(11),.7,.010,.4,6.28,11))*fibres;
 float h=0.;float ed=0.;if(crumple>.01){float a=1.;for(int i=0;i<5;i++){ivec2 d=ivec2(r2(ivec2(i,3),13)*float(3+i*3))-ivec2(1+i,1+i);if(d.x==0&&d.y==0)d=ivec2(1,2);float w=dot(u,vec2(d))+r1(ivec2(i,5),15)+.35*gn(u,ivec2(2+i),17+i);float t=abs(fract(w)-.5)*2.;h+=a*t;ed=max(ed,a*(1.-smoothstep(.0,.035,min(t,1.-t)/float(1+i)*2.)));a*=.62;}Cel c=cel(bend(u,ivec2(5),3,.5,19),ivec2(6),1.,21);vec4 r=r4(c.id,23);h=h*.30+.5*dot(c.to,r.xy-.5)+.2*r.z;}
 float st=stains*smoothstep(.15,.6,fbm(bend(u,ivec2(3),3,.6,25),ivec2(3),5,.6,27));vec3 col=c_main*(1.+.03*fine+.045*cloud);col=mix(col,c_fibre,sat(.35*f+.45*st));col*=1.-.10*ed*crumple;
 s.col=col;s.h=.5+.55*crumple*(h-.35)+.012*(fine*tooth+cloud*.6)+.02*f;s.rough=.86-.08*ed*crumple;
}
