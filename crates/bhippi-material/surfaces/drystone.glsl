//! name: Stone wall
//! kind: masonry
//! about: Field stones laid on each other, every one of another size and tone, with dark gaps between them or mortar.
//! size: 1.8
//! deep: 0.06
//! lay: up
//! needs: stone_tools
//! set flat_ 0.6 0..1 Round field stones or flat, long ones
//! set round_ 0.4 0..1 Broken or rounded edges
//! set gap 0.4 0..1 How wide the gaps are
//! set mortar 0.0 0..1 Laid dry (0) or in mortar (1)
//! set tones 0.6 0..1 How different the stones are
//! color main #7a7367 The stones
//! color second #877860 Brown stones
//! color third #5a5856 Dark stones
//! color mortar #857c6d The mortar
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.57,3);vec4 e=f4(u,ivec2(18),2,.45,27);vec4 b=f4(u,ivec2(40),4,.68,23);vec4 c=f4(u,ivec2(230),2,.85,41);ivec2 n=flat_>.5?ivec2(5,13):ivec2(7,8);
 Cel p=boxes(u+.0050*e.xy+.005*a.xy,n,.92,.62,11);vec4 r=r4(p.id,12);vec4 k=r4(p.id,14);float cell_=uSize/float(n.y);float d=p.edge*cell_-mix(.001,.011,gap)*(.6+.8*k.x)-.0040*e.z*(1.2-round_);
 float dome=1.-pow(1.-sat(d/mix(.026,.050,round_)),2.6);vec4 f=broken(u+.004*b.zw+.03*r.xy,n*ivec2(5,4),1.,15.,1.5,.3,17);float beds=flat_*gn(vec2(u.x+r.x,u.y+.05*r.y+.006*b.x),ivec2(4,120),19);
 float hs=.08+.58*dome+.20*(r.z-.5)+dot(p.to,k.yz-.5)*.30+.105*f.x*(1.-.6*round_)*dome+.030*b.x+.012*c.x+.022*beds+min(d,0.)*5.;float hj=mix(.06+.04*b.y,.40+.040*b.y+.020*c.w+.05*a.x,mortar);float on=smoothstep(-.012,.030,hs-hj);
 float t=r.w;vec3 st=t<.45?c_main:t<.72?mix(c_main,c_second,tones):mix(c_main,c_third,tones);st*=1.+tones*.50*(k.w-.5);st*=mix(vec3(1),vec3(1.07,1.,.90),k.x);st*=1.+.10*b.w+.08*c.y+.12*(f.z-.5)+.07*beds+.20*(sat(c.z-.35)-sat(-c.z-.35));st=over(st,c_third*.6,.45*smoothstep(.0,1.,a.y+.4*b.z));
 st*=mix(mix(.35,.72,mortar),1.05,smoothstep(.0,.34,hs-hj+.05*b.z));vec3 j=mix(c_third*.10,c_mortar*(1.+.14*b.x+.15*c.y),mortar);float sm=mortar*smoothstep(.3,1.1,b.y+1.1*(1.-sat((hs-hj)/.20))-.2);st=over(st,j,.8*sm);
 s.col=mix(j,st,on);s.h=mix(hj,hs,on);s.rough=.90+.05*b.x;s.ao=mix(mix(.30,.85,mortar),1.,smoothstep(.0,.30,hs-hj));
}
