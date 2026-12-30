//! name: Dry mud
//! kind: ground
//! about: A dried out pond: plates that shrank and curl up at their rims, a net of finer cracks, dust in the gaps.
//! size: 1.2
//! deep: 0.026
//! lay: up
//! needs: stone_tools
//! set plates 0.5 0..1 How big the plates are
//! set curl 0.45 0..1 How far the rims rise
//! set gap 0.5 0..1 How wide the cracks are
//! set fine_ 0.5 0..1 Finer cracks in the plates
//! set damp 0.0 0..1 Still damp
//! color main #8f8069 The mud
//! color dark #4b3e31 In the cracks
//! color light #aa9c85 Its dry skin
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.55,3);vec4 b=f4(u,ivec2(24),4,.60,23);vec4 c=f4(u,ivec2(210),2,.85,41);int n=int(mix(12.,5.,plates));Cel p=cell(u+.022*a.xy+.0028*b.xy,ivec2(n),.88,11);vec4 r=r4(p.id,12);Cel q=cell(u+.31+.006*b.zw+.0008*c.xy,ivec2(n*3+1),1.,13);vec4 k=r4(q.id,14);
 float w=uSize/float(n);float g=mix(.0015,.0085,gap)*(.55+.9*sat(.5+.6*a.z));float d=p.edge*w-g-.0006*c.z;float on=smoothstep(-.0015,.0025,d);float rim=exp(-sat(d)/.016);
 float cr=(1.-smoothstep(.010,.045,q.edge))*smoothstep(-.05,.55,a.w+.5*(k.x-.5)+fine_-.35);float top=.60+.09*(r.x-.5)+curl*.34*rim*(.35+.9*r.y)*(.7+.5*a.y)+dot(p.to,r.zw-.5)*.16*(.4+curl)+.030*b.x+.012*c.x+.05*(k.z-.5)*fine_-.16*cr;float low=.10+.06*b.y+.04*c.y;
 vec3 col=mix(c_main,c_light,sat(.45+.30*a.y+.35*rim+.45*(r.x-.5)+.12*b.y));col*=1.+.07*c.y+.07*b.w+.10*(k.w-.5)+.14*(sat(c.z-.4)-sat(-c.z-.4));col=over(col,c_dark,.70*cr);col*=mix(vec3(1),vec3(.52,.49,.46),damp*(.7+.3*a.x));
 s.col=mix(c_dark*(.80+.3*c.y+.3*b.y),col,on);s.h=mix(low,top,on);s.rough=mix(.95,mix(.90,.45,damp)+.04*c.w,on);s.ao=mix(.40,1.,smoothstep(-.003,.006,d));
}
