//! name: Rough rock
//! kind: stones
//! about: A broken rock face: flat breaks at every size, ledges, a few dark joints, stains of iron and water.
//! size: 2.4
//! deep: 0.21
//! needs: stone_tools
//! set ledges 0.35 0..1 Broken every way (0) or in beds with ledges (1)
//! set cracks_ 0.45 0..1 Dark joints between the blocks
//! set grains 0.5 0..1 Fine grain
//! set iron 0.35 0..1 Stains of rust
//! set wet 0.0 0..1 Water runs over it
//! set lichen 0.2 0..1 Lichen
//! color main #766f66 The rock
//! color dark #403b36 In the joints
//! color light #9c9488 Weathered edges
//! color iron #8a6040 Stains of rust
//! color lichen #9a9a80 Lichen
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),6,.56,3);vec4 b=f4(u,ivec2(22),5,.66,23);vec4 c=f4(u,ivec2(210),2,.85,41);
 vec2 q=u+.034*a.xy*(1.-.55*ledges)+.0022*b.xy;ivec2 n=ledges>.5?ivec2(3,7):ivec2(4,4);
 vec4 f=broken(q,n,.95,34.,1.5,.25+.75*ledges,11);vec4 g=broken(q+.010*a.zw,n*3-ivec2(1,2),.95,24.,1.6,.2+.6*ledges,13);vec4 k=broken(q+.004*b.zw,n*8+ivec2(1),1.,14.,1.7,.2+.4*ledges,17);
 float beds=ledges*gn(vec2(u.x,u.y+.012*a.x),ivec2(2,34),19);float big=.20*f.x+.105*g.x+.042*k.x+.075*a.z;
 float joint=cracks_*max(smoothstep(.72,1.,f.y)*step(.30,f.w+.25*a.w),.6*smoothstep(.80,1.,g.y)*smoothstep(.35,.7,g.w+.4*a.y));
 float h=.42+big+.030*beds+.026*b.x+.010*grains*c.x+.03*(b.y>0.?b.y*b.y:0.)-.10*joint;
 float edge=smoothstep(.35,.95,max(f.y,.8*g.y))*(1.-joint);float hollow=smoothstep(.49,.17,h+.05*b.z);
 vec3 col=mix(c_main,c_light,sat(.35*(f.z-.4)+.45*(g.z-.45)+.22*a.x+.25*edge*smoothstep(-.2,.6,b.w)));col*=1.+.12*b.y+.11*c.y*grains+.16*(k.z-.5)+.06*beds;
 col=over(col,c_iron*(1.+.3*b.x),iron*.85*smoothstep(-.05,.9,a.w+.45*b.w+.3*(g.w-.5)));col=over(col,c_dark,.70*hollow);col*=1.+.20*grains*(sat(c.z-.3)-sat(-c.z-.3));
 float li=lichen*smoothstep(.25,.62,a.y+.55*b.z+.2*(h-.4));col=over(col,c_lichen*(1.+.25*c.w+.2*b.x),1.3*li);col=over(col,c_dark*.35,.85*joint);
 float w=0.;if(wet>.01){vec4 v=g4(u+vec2(.02*a.x,0),ivec2(9,1),61);w=wet*smoothstep(-.3,.5,v.x+.35*a.z+.25*b.z);col*=mix(vec3(1),vec3(.42,.43,.45),w);}
 s.col=col;s.h=h;s.rough=mix(.90+.05*b.z-.06*edge,.16+.10*sat(b.x+.3),w);s.ao=1.-.55*joint;s.spec=1.-.4*li;
}
