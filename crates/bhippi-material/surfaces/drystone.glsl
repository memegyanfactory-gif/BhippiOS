//! name: Stone wall
//! kind: masonry
//! about: Field stones laid on each other, every one of another size and tone, with dark gaps between them or mortar.
//! size: 1.8
//! deep: 0.075
//! lay: up
//! needs: stone_tools
//! set flat_ 0.6 0..1 Round field stones or flat, long ones
//! set round_ 0.4 0..1 Broken or rounded edges
//! set gap 0.4 0..1 How wide the gaps are
//! set mortar 0.0 0..1 Laid dry (0) or in mortar (1)
//! set tones 0.6 0..1 How different the stones are
//! color main #7f776b The stones
//! color second #8f7f68 Brown stones
//! color third #5c5a58 Dark stones
//! color mortar #8d8475 The mortar
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.57,3);vec4 b=f4(u,ivec2(20),5,.66,23);vec4 c=f4(u,ivec2(190),2,.85,41);ivec2 n=flat_>.5?ivec2(5,13):ivec2(7,8);
 Cel p=boxes(u+.0040*b.xy+.006*a.xy,n,.92,.75,11);vec4 r=r4(p.id,12);vec4 k=r4(p.id,14);float cell_=uSize/float(n.y);float d=p.edge*cell_-mix(.002,.012,gap)*(.6+.8*k.x)-.0026*b.z*(1.2-round_);float in_=smoothstep(-.003,.009,d);
 float dome=1.-pow(1.-sat(d/mix(.012,.034,round_)),2.6);vec4 f=broken(u+.004*b.zw+.03*r.xy,n*ivec2(5,4),1.,17.,1.5,.3,17);float beds=flat_*gn(vec2(u.x+r.x,u.y+.05*r.y+.006*b.x),ivec2(4,120),19);
 float face=.50+.22*(r.z-.5)+dot(p.to,k.yz-.5)*.34+.115*f.x*(1.-.6*round_)+.045*b.x+.020*c.x+.030*beds;float top=mix(.10,face,.25+.75*dome);
 float lowG=.02+.05*b.y;float lowM=.46+.05*b.y+.04*c.w+.05*a.x;float low=mix(lowG,lowM,mortar);
 float t=r.w;vec3 st=t<.45?c_main:t<.72?mix(c_main,c_second,tones):mix(c_main,c_third,tones);st*=1.+tones*.50*(k.w-.5);st*=mix(vec3(1),vec3(1.07,1.,.90),k.x);st*=1.+.13*b.w+.12*c.y+.12*(f.z-.5)+.07*beds+.20*(sat(c.z-.35)-sat(-c.z-.35));st*=mix(.62,1.05,smoothstep(.15,.60,top));st=over(st,c_third*.6,.45*smoothstep(.0,1.,a.y+.4*b.z));
 vec3 j=mix(c_third*.16,c_mortar*(1.+.14*b.x+.15*c.y),mortar);float sm=mortar*smoothstep(.3,1.,b.y+.9*(1.-sat(d/.014)));st=over(st,j,.8*sm);
 s.col=mix(j,st,in_);s.h=mix(low,max(top,mortar*low*in_*.0+top),in_);s.rough=.90+.05*b.x;s.ao=mix(mix(.25,.9,mortar),1.,smoothstep(-.004,.008,d));
}
