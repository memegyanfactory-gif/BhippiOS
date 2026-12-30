//! name: Smooth metal
//! kind: metals
//! about: Milled or polished metal with hairlines, smears and faint waves.
//! size: 0.5
//! deep: 0.00006
//! set polish 0.75 0..1 How far it was polished
//! set hairlines 0.35 0..1 Fine scratches from wiping
//! set smears 0.3 0..1 Smears and finger marks
//! set waves 0.15 0..1 How uneven the sheet is
//! color main #c8c9cb The metal
void surface(vec2 u,inout Surf s){
 float cloud=fbm(u,ivec2(2),4,.55,3);
 float smear=smoothstep(.0,.9,fbm(bend(u,ivec2(3),3,.35,8),ivec2(4,9),6,.70,21))*smoothstep(-.4,.6,fbm(u,ivec2(3),3,.5,23));
 float a=scratch(u,ivec2(5),.95,.0045,.25,2.4,31);float b=scratch(u+.31,ivec2(8),.95,.0055,.1,3.1,37);float c=scratch(u+.13,ivec2(15),.9,.008,.4,6.2,41);float d=scratch(u+.57,ivec2(27),.9,.014,0.,6.2,43);
 float line=max(max(a,b),max(c*.8,d*.6))*hairlines;
 s.metal=1.;s.col=c_main*(1.-.05*smear*smears-.04*sat(-cloud));
 s.h=.5+.42*waves*fbm(u,ivec2(4),3,.4,61)-.30*line+.012*fbm(u,ivec2(160),3,.7,71);
 float base=mix(.46,.045,pow(polish,.8));
 s.rough=base+smears*(.03+.16*smear)*(1.2-polish*.5)+.16*line+.03*cloud*(1.-polish);
}
