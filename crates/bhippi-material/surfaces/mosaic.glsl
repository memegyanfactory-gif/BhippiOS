//! name: Mosaic
//! kind: ceramics
//! about: Small squares of glass or stone set by hand in cement, no two alike, in clouds of four colours.
//! size: 0.5
//! deep: 0.0024
//! lay: up
//! needs: stone_tools
//! set loose 0.45 0..1 In a net, or set by hand
//! set joint 0.4 0..1 How wide the joints are
//! set clouds 0.5 0..1 Colours mixed, or in clouds
//! set tones 0.5 0..1 How different the squares are
//! set matt 0.0 0..1 Glass (0) or stone (1)
//! set dirt 0.25 0..1 Dirt in the joints
//! color main #3f6d78 Most of them
//! color second #2c4a5e Others
//! color third #7fa3a3 Others
//! color fourth #c2c5b6 A few
//! color grout #b3aea2 Cement
//! look coat=1 coat_rough=0.04 coat_bump=0.6
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(2),5,.58,3);vec4 b=f4(u,ivec2(30),4,.62,23);vec4 c=f4(u,ivec2(200),2,.85,41);ivec2 n=ivec2(22);vec2 p=(u+loose*.0022*b.xy)*vec2(n);p.x+=loose*.5*(r1(ivec2(5,wr(ivec2(0,int(floor(p.y))),n).y),9)-.5)*1.6;vec2 i=floor(p);ivec2 id=wr(ivec2(i),n);vec4 r=r4(id,3);vec4 k=r4(id,5);float w=uSize/22.;
 vec2 in_=rot((r.x-.5)*.22*loose)*((p-i-.5)*w)+(r.yz-.5)*.0016*loose;vec2 o=abs(in_)-.5*w+mix(.0007,.0024,joint)+(k.xy)*.0012*loose+.0012;float d=.0012-length(max(o,0.))-min(max(o.x,o.y),0.)-.0003*c.x-loose*.0008*smoothstep(.3,1.,b.z);float on=smoothstep(-.0002,.0006,d);float soft_=1.-pow(1.-sat(d/.0022),2.2);
 vec2 mid=(vec2(id)+.5)/22.;float t=mix(r.w,sat(.5+.75*gn(mid,ivec2(2),51)+.35*gn(mid,ivec2(5),53)+.55*(r.w-.5)),clouds);vec3 col=t<.40?c_main:t<.62?c_second:t<.90?c_third:c_fourth;col*=1.+tones*.55*(k.z-.5);col*=mix(vec3(1),vec3(1.08,1.,.92),tones*(k.w-.4));col*=1.+.06*b.x+.09*c.y*matt;col=over(col,col*1.3,.25*(1.-matt)*smoothstep(-.4,.6,dot(in_/w,k.xy-.5)*3.));
 float grime=dirt*smoothstep(-.5,.8,a.y+.35*b.y);vec3 gr=c_grout*(1.+.14*c.x+.10*b.w)*(1.-.6*grime);
 s.col=mix(gr,col,on);s.h=mix(.34+.10*c.x+.05*b.x,.60+.20*soft_+.12*(r.z-.5)*loose+dot(in_/w,k.xy-.5)*(.10+.22*loose)+.02*b.w,on);s.rough=mix(.94,mix(.10+.05*b.y,.55,matt),on);s.spec=on*(1.-.8*matt);s.ao=mix(.7,1.,on);
}
