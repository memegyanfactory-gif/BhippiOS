//! name: Rubber
//! kind: plastics
//! about: Matt black rubber with a grey bloom, small cracks, dust; smooth, studded or ribbed.
//! size: 0.3
//! deep: 0.0022
//! set studs 0.0 0..1 Round studs
//! set ribs 0.0 0..1 Ribs
//! set bloom 0.4 0..1 Grey bloom of age
//! set cracks_ 0.2 0..1 Small cracks
//! color main #1d1d1e The rubber
//! color bloom #5a5856 The bloom
void surface(vec2 u,inout Surf s){
 float fine=fbm(u,ivec2(160),3,.8,3);float slow=fbm(u,ivec2(4),5,.6,5);vec2 f=fract(u*12.)-.5;float st=studs*smoothstep(.34,.27,length(f));float rb=ribs*smoothstep(.12,.22,abs(fract(u.y*30.)-.5));float cr=cracks_*max(cracks(u,ivec2(11),.030,.5*cracks_,7),.7*cracks(u+.3,ivec2(26),.035,.5*cracks_,9));
 float top=studs>.01||ribs>.01?max(st,rb):.5;float b=bloom*sat(.35+.65*slow+.25*fine)*mix(1.,.55,top);
 s.col=mix(c_main*(1.+.12*fine),c_bloom,.55*b)*(1.-.5*cr);s.h=.16+.72*max(st,rb)+.03*fine*(1.-.5*top)+.015*slow-.10*cr+(studs+ribs<.02?.3:0.);s.rough=.72+.16*b+.05*fine;
}
