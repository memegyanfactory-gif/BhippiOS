//! name: Snow
//! kind: ground
//! about: Snow that light goes into: soft drifts, grains that glitter, crumbs, prints of boots, grey and sandy where people walk.
//! size: 1.5
//! deep: 0.055
//! lay: up
//! needs: stone_tools
//! set drifts 0.5 0..1 Flat or drifted
//! set crust 0.35 0..1 Powder or crumbs and crust
//! set prints 0.0 0..1 Prints of boots
//! set dirt 0.0 0..1 Sand and dirt in it
//! color main #e3e6ea The snow
//! color shade #c2ccd8 In the hollows
//! color dirt #6d6152 The dirt
//! look scatter=0.4 scatter_color=#a9c4e6 ior=1.31
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(2,3),5,.46,3);vec4 b=f4(u,ivec2(24),4,.62,23);vec4 c=f4(u,ivec2(230),2,.9,41);Cel p=cell(u+.008*b.xy,ivec2(47),1.,11);vec4 r=r4(p.id,12);float crumb=pow(sat(1.-sq(p.f1*(1.10+1.0*r.y))),1.4)*step(.62-.45*crust,r.x)*(.25+.75*r.z);
 float h=.55+drifts*(.24*a.x+.05*gn(u+.03*a.zw,ivec2(3,9),31))+.030*b.x*(.4+crust)+.016*c.x+crust*.12*crumb;float press=0.;
 if(prints>.01){ivec2 n=ivec2(3);vec2 q=u*3.;ivec2 i=ivec2(floor(q));vec2 f=q-vec2(i);for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec4 e=r4(wr(i+g,n),51);if(e.w>.35+.65*prints)continue;float w=(e.z-.5)*2.2+(e.w>.5?3.1416:0.);vec2 o=rot(w)*((f-vec2(g)-.5-(e.xy-.5)*.8)*uSize/3.)+.0034*b.xy;float dp=.45+.55*fract(e.w*7.13);float t=o.y/.148;float wide=(mix(.036,.051,smoothstep(-.4,.45,t))-.010*exp(-sq((t+.12)/.22)))*sqrt(sat(1.-pow(abs(t),6.)));float d=min(wide-abs(o.x),(1.-abs(t))*.148);float in_=smoothstep(-.004,.006,d);
   float tread=smoothstep(.30,.46,abs(fract(o.y*44.+.5*abs(o.x)*30.)-.5)*2.*.9)*smoothstep(.004,.010,d);float z=mix(h,.18+.05*b.y+.05*crumb+.06*tread*dp,dp);float rim=exp(-sq((d+.012)/.011))*(1.-in_)*(.6+.6*b.x);h=mix(h+.13*rim*dp,z,in_);press=max(press,in_*dp);}}}
 float low=smoothstep(.62,.22,h);vec3 col=mix(c_main,c_shade,.60*low);col*=1.+.022*c.y+.02*b.y;float soil=dirt*smoothstep(-.35,.9,a.y+.40*b.z+.35*press+.3*low);col=mix(col,c_dirt*(1.+.3*b.w),.62*soil);float bit=smoothstep(.2,.6,spots(u+.003*b.xy,ivec2(90),.35*dirt,.2,21));col=over(col,c_dirt*.5,bit);
 float glint=r1(ivec2(floor(u*1400.)),17);s.col=col;s.h=h;s.rough=mix(.72,.40,.5*press)+.06*c.z-.12*soil;s.spec=1.+1.*smoothstep(.990,1.,glint)*(1.-soil);
}
