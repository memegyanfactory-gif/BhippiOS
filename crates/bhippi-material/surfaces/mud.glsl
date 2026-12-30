//! name: Wet mud
//! kind: ground
//! about: Soft wet earth, driven through: ruts with the print of a tyre, pressed up at their sides, water in the low places.
//! size: 1.8
//! deep: 0.075
//! lay: up
//! needs: stone_tools
//! set tracks 0.7 0..1 Tyre tracks
//! set water 0.45 0..1 Water in the hollows
//! set lumps 0.5 0..1 Lumps and crumbs
//! set wet 0.6 0..1 Damp or dripping wet
//! color main #5a4e43 The mud
//! color dark #3a312a Wet mud
//! color water #4a3f31 What the water looks like
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.55,3);vec4 b=f4(u,ivec2(17),4,.50,23);vec4 c=f4(u,ivec2(180),2,.85,41);Cel p=cell(u+.010*b.xy,ivec2(34),1.,11);vec4 r=r4(p.id,12);float crumb=sqrt(sat(1.-sq(p.f1*(1.2+.9*r.y))))*step(.45,r.x)*r.z;
 float h=.52+.19*a.x+.055*b.x+.030*g4(u,ivec2(44),51).x+.007*c.x+lumps*.13*crumb;float rut=0.;
 if(tracks>.01){float x=(fract(u.x*2.+.05*a.y)-.5)*uSize*.5;float ax=abs(x)+.006*b.y;rut=tracks*(1.-smoothstep(.095,.125,ax));float v=u.y*22.+sign(x)*.5+ax*19.+.20*b.z;float f=abs(fract(v)-.5)*2.;float lug=smoothstep(.40,.58,f)*(1.-smoothstep(.088,.100,ax))*smoothstep(.010,.020,ax);float clear_=smoothstep(-.9,.1,a.z+.4*b.w);h=mix(h,.27+.05*a.x+.020*b.x+.012*c.x+.17*lug*clear_,rut);h+=tracks*.15*exp(-sq((ax-.142)/.022))*(.6+.5*b.x);}
 float level=mix(.12,.62,water)+.05*a.w;float w=water<.01?0.:smoothstep(.022,-.006,h-level);float damp=sat(wet*(1.2-.9*(h-.40))+.25*b.w*wet);
 vec3 col=mix(c_main,c_dark,damp);col*=1.+.12*b.z+.09*c.y+.10*a.y+.16*(sat(c.z-.35)-sat(-c.z-.35))*(1.-w);col=mix(col,c_water*(.42+.15*a.z),.88*w);float ro=mix(.90,.30+.10*b.w+.05*c.w,damp);
 s.col=col;s.h=mix(h,level,w);s.rough=mix(ro,.035,w);s.ao=1.;
}
