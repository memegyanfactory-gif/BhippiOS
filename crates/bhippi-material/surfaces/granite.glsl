//! name: Granite
//! kind: stones
//! about: Crystals grown into each other: pale and coloured feldspar, grey quartz, black mica.
//! size: 0.4
//! deep: 0.0004
//! needs: stone_tools
//! set grain 0.5 0..1 How coarse the crystals are
//! set black 0.35 0..1 How much mica
//! set coloured 0.4 0..1 How much coloured feldspar
//! set polish 0.8 0..1 Rough sawn to polished
//! color main #bab5ad Pale feldspar
//! color second #977668 Coloured feldspar
//! color quartz #7f8083 Quartz
//! color mica #1b1b1d Mica
void surface(vec2 u,inout Surf s){
 int n=int(mix(110.,32.,grain));vec4 a=f4(u,ivec2(4),5,.56,3);vec4 b=f4(u,ivec2(n*2),3,.7,23);vec4 c=f4(u,ivec2(260),2,.85,41);vec2 q=u+.26*b.xy/float(n);
 Cel p=cell(q,ivec2(n),1.,5);Cel k=cell(u+.12*b.zw/float(n),ivec2(n*2+3),1.,9);vec4 r=r4(p.id,15);vec4 e=r4(k.id,17);vec4 m=r4(k.id,19);
 float kind=r.x+.16*a.x;vec3 col;float ro=0.;if(coloured>.01&&kind<coloured*.75){col=c_second*(.82+.34*r.y);col*=1.+.07*gn(rot(r.z*6.28)*u,ivec2(3,130),25);}else if(kind<.70){col=c_main*(.84+.26*r.y);}else{col=c_quartz*(.76+.42*r.y);ro=-.02;}
 if(e.x>.82)col=mix(col,c_quartz*(.70+.5*e.y),.85);float dark=0.;if(e.z<black*.52+.10*a.y){dark=1.;col=c_mica*(.8+1.8*m.x*m.x);ro=.05;}
 // Crystals let light in: pale clouds in them, dark at their borders.
 col*=1.+.10*b.x+.07*c.y;col=over(col,col*1.18+.01,.5*(1.-dark)*smoothstep(-.1,.8,c.z+.4*b.z));col*=1.-.16*(1.-smoothstep(.0,.07,p.edge))*(1.-dark);col=over(col,vec3(.24,.15,.09),.18*(1.-polish)*smoothstep(.1,1.,a.z+.3*b.y));
 float pit=smoothstep(.2,.8,spots(u+.002*b.xy,ivec2(62),.20,.25,31));
 s.col=col;s.h=.60+mix(.26,.008,polish)*(.8*c.x+.9*(m.y-.5)+.7*(r.z-.5)+.35*b.w)-.22*pit;s.rough=mix(.84,.055,polish)+ro*(.4+polish)+.10*pit+.03*c.w*(1.-polish);s.spec=1.+.35*dark;
}
