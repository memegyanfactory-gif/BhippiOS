//! name: Car paint
//! kind: paints
//! about: Colour with fine metal or mica flakes in it, under clear lacquer.
//! size: 0.12
//! deep: 0.00002
//! set flakes 0.55 0..1 How many flakes
//! set big 0.3 0..1 How big they are
//! set metallic 0.6 0..1 Plain colour (0) or metallic (1)
//! set shift 0.0 0..1 Flakes of the second colour
//! color main #7a1420 The colour
//! color flake #d9d2cc The flakes
//! color second #6a3f8a Flakes that lean another way
//! look coat=1 coat_rough=0.015 coat_bump=0
void surface(vec2 u,inout Surf s){
 int n=int(mix(520.,230.,big));Cel a=cel(u,ivec2(n),1.,3);vec4 r=r4(a.id,5);Cel b=cel(u+.37,ivec2(n*2/3),1.,7);vec4 e=r4(b.id,9);
 float f=step(r.x,flakes*.62)*smoothstep(.75,.35,a.f1);float g=step(e.x,flakes*.40)*smoothstep(.75,.35,b.f1);float slow=fbm(u,ivec2(3),3,.5,11);
 vec3 fl=mix(c_flake,c_second,step(1.-shift,r.y));fl=mix(fl,c_main*1.6+.03,.55);float hit=max(f*(.35+.65*r.z),g*(.25+.6*e.z));
 s.col=mix(c_main*(1.+.03*slow),fl,hit*metallic);s.metal=metallic*(.35+.65*hit);s.h=.5+f*dot(a.to,(r.zw-.5))*1.1+g*dot(b.to,(e.zw-.5))*1.3;s.rough=mix(.45,.34,metallic)-.08*hit;
}
