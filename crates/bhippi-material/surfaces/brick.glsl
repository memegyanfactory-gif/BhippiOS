//! name: Brickwork
//! kind: masonry
//! about: Fired bricks in lime mortar, every one of another shape and tone: chipped, smeared with mortar, sooty, white with salt.
//! size: 0.9
//! deep: 0.015
//! lay: up
//! needs: stone_tools
//! set tones 0.6 0..1 How different the bricks are
//! set old 0.45 0..1 Chipped and crumbled edges
//! set joint 0.5 0..1 How deep the mortar lies
//! set smear 0.4 0..1 Mortar smeared over the bricks
//! set lime 0.25 0..1 White bloom of salt and lime
//! set soot 0.35 0..1 Soot and dirt in clouds
//! set smooth_ 0.3 0..1 Hand made (0) or machine cut (1)
//! set bond 0.0 0..1 All lengthwise, or every second row with the heads out
//! color main #7f5a4c The bricks
//! color second #57423b Dark bricks
//! color third #957662 Pale bricks
//! color mortar #8e867a Mortar
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.56,3);vec4 b=f4(u,ivec2(26),4,.64,23);vec4 c=f4(u,ivec2(170),2,.85,41);float hand=1.-.75*smooth_;
 vec2 p=(u+hand*(.0009*b.xy+.0010*a.xy))*vec2(4,12);float row=floor(p.y);bool heads=bond>.5&&mod(row,2.)>.5;ivec2 n=ivec2(heads?8:4,12);if(heads)p.x=p.x*2.+.5;else if(bond<.5)p.x+=.5*mod(row,2.);
 vec2 i=floor(p);ivec2 id=wr(ivec2(i),n)+ivec2(0,heads?40:0);vec4 r=r4(id,13);vec4 k=r4(id,15);vec4 e=r4(id,17);vec2 size=uSize/vec2(n);
 // The place in the brick in metres; every brick lies a little askew.
 vec2 w=rot((r.x-.5)*.020*hand)*((p-i-.5)*size)+(r.yz-.5)*vec2(.005,.0035)*hand;vec2 o=abs(w)-(.5*size-.0052-(k.xy-.35)*.0022*hand)+.004;float d=.004-length(max(o,0.))-min(max(o.x,o.y),0.);
 d-=old*(.011*smoothstep(.12,1.1,b.z+.45*a.z)+.004*sat(b.w+.3*c.x))+.0007*c.x*(.4+old);float in_=smoothstep(-.0007,.0014,d);float bevel=1.-smoothstep(0.,.007,d);
 float crease=hand*smoothstep(.22,.85,gn(vec2(u.x+r.w,u.y+.3*b.y*.02),ivec2(9,64),19)+.35*b.w);float pit=smoothstep(.1,.8,spots(u+.0022*b.xy+.0006*c.xy,ivec2(118),.08+.16*old,.18,51));
 vec3 br=k.z<.52?c_main:k.z<.77?mix(c_main,c_second,tones):mix(c_main,c_third,tones);br*=1.+tones*.34*(k.w-.5);br*=mix(vec3(1),vec3(1.10,.97,.86),tones*(e.w-.35));
 br=over(br,c_second*.55,tones*.85*smoothstep(.62,1.,e.x)*smoothstep(-.35,.75,1.6*w.x/size.x*sign(e.y-.5)+.45*b.x+.4*a.w));
 br*=1.+.13*b.y+.10*c.y+.07*a.y;br*=1.+.26*(smoothstep(.45,.95,c.z)-smoothstep(.40,.95,-c.z));br=over(br,c_second*.42,.45*pit+.16*crease);br*=1.+.22*old*bevel;
 vec3 mo=c_mortar*(1.+.13*b.w+.17*c.w+.12*a.x);mo=over(mo,mo*.55,smoothstep(.35,1.,-b.x+.3*c.z)*.5);
 float sm=smear*smoothstep(.15,.95,a.z+.55*b.x+.75*(1.-sat(d/.020))+.18*c.w-.1);float white=lime*smoothstep(.10,.95,a.w+.45*b.z+.25*bevel)*(.65+.45*c.y);
 br=over(br,mo,.8*sm);br=over(br,vec3(.52,.50,.46),.75*white);vec3 col=mix(mo,br,in_);float black=soot*smoothstep(-.25,1.,a.x+.35*b.x);col*=1.-.62*black;
 float face=.80+hand*(.15*(e.y-.5)+dot(w/size,e.zw-.5)*.17)+.050*b.x*hand+.022*c.x-.15*pit-.05*crease-.13*bevel*bevel+.05*sm;float low=mix(.70,.20,joint)+.09*b.w+.05*c.w;
 s.col=col;s.h=mix(min(low,face),face,in_);s.rough=mix(.95,.87+.06*c.x-.05*b.y,in_)-.05*black;s.ao=mix(mix(1.,.72,joint),1.,smoothstep(-.004,.003,d))*(1.-.35*pit*in_);
}
