//! name: Skin
//! kind: skin
//! about: Human skin: a net of fine lines, pores, redness and freckles.
//! size: 0.07
//! deep: 0.00018
//! needs cloth_tools
//! set lines_ 0.6 0..1 The net of lines
//! set pores 0.4 0..1 Pores
//! set blush 0.5 0..1 Red and yellow under it
//! set freckles 0.2 0..1 Freckles and moles
//! set veins 0.2 0..1 Veins that shine through
//! set old 0.2 0..1 Wrinkles
//! set oily 0.4 0..1 Dry to oily
//! color main #c99b7f The skin
//! color red #b56a58 Blood under it
//! color brown #7a4b35 Freckles
//! color blue #8f8f93 Veins
//! look ior=1.4 scatter=0.5 scatter_color=1,0.42,0.25 sheen=0.05
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(2),4+Z0,.55,3);float mid=fbm(u,ivec2(13),4+Z0,.62,5);float mic=fbm(u,ivec2(300),2+Z0,.8,7);
 // Deeper lines part the skin into small fields, finer ones cut these again.
 vec2 q=u+.0016*vec2(fbm(u,ivec2(40),2+Z0,.5,9),fbm(u,ivec2(40),2+Z0,.5,10));Cel a=cell_(q,ivec2(46,40),1.,11);Cel c=cell_(q+.37,ivec2(104,92),1.,15);vec4 r=r4(c.id,17);float some=.30+.70*smoothstep(-.35,.45,gn(u,ivec2(19),13)+.5*mid);float ln=lines_*sat(.80*(1.-smoothstep(.0,.13,a.edge))*some+.50*(1.-smoothstep(.02,.20,c.edge))*(.45+.55*r4(a.id,14).x));
 float po=pores*smoothstep(.25,.75,dots_(bend(u,ivec2(40),2+Z0,.4,19),ivec2(44),.62,.35,21));float wr_=0.;if(old>.01){vec2 b=bend(u,ivec2(3),3+Z0,.7,23);float w=1.-min(abs(gn(b,ivec2(3,10),25))*6.,1.);wr_=old*w*w*smoothstep(-.4,.3,slow);}
 float h=.72+.14*lines_*sat(1.-sq(c.f1*1.2))-.42*ln-.38*po-.5*wr_+.03*mic+.03*(r.x-.5);
 vec3 col=c_main*(1.+.05*slow+.035*mic);col=mix(col,c_red,sat(blush*(.26+.34*mid+.30*slow)));col=mix(col,col*vec3(1.05,1.02,.86),sat(blush*(.35-.5*mid)));
 float ve=veins>.01?veins*pow(1.-min(abs(gn(bend(u,ivec2(3),3+Z0,.8,27),ivec2(2,3),29))*5.5,1.),1.5)*smoothstep(0.,.5,slow+.2):0.;col=mix(col,c_blue,.34*ve);
 float fr=0.;if(freckles>.01){float f=dots_(bend(u,ivec2(60),2+Z0,.18,31),ivec2(17),.55*freckles,.12,33);float g=dots_(bend(u+.4,ivec2(50),2+Z0,.20,35),ivec2(7),.35*freckles,.10,37);fr=max(smoothstep(.0,.55,f)*.55,smoothstep(.1,.4,g)*.8);}col=mix(col,c_brown,fr*.75);
 col=mix(col,c_red*.82,.13*ln+.32*po+.28*wr_);s.col=col;s.h=sat(h);s.rough=mix(.62,.40,oily)+.10*ln+.05*slow+.06*mid-.05*po;s.ao=1.-.25*max(ln,po);
}
