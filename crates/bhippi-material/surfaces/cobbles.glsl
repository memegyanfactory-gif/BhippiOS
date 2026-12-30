//! name: Cobbles
//! kind: ground
//! about: Paving of small stones that stand out of the sand or the moss between them, rounded by carts and feet.
//! size: 1.3
//! deep: 0.026
//! lay: up
//! needs: stone_tools
//! set rows 1.0 0..1 Field stones (0) or setts in rows (1)
//! set round_ 0.55 0..1 How round they are worn
//! set gap 0.4 0..1 How wide the joints are
//! set worn 0.45 0..1 Polished by feet
//! set moss 0.15 0..1 Moss in the joints
//! set tones 0.5 0..1 How different the stones are
//! color main #6d6a66 The stones
//! color second #7c7061 Brown stones
//! color third #53555a Dark stones
//! color joint #5e5344 Sand in the joints
//! color moss #434728 Moss
void surface(vec2 u,inout Surf s){
 vec4 S=f4(u,ivec2(3),4,.55,31);vec4 A=f4(u,ivec2(13),2,.45,3);vec4 B=f4(u,ivec2(44),4,.70,23);vec4 C=f4(u,ivec2(240),2,.85,41);vec2 to;vec4 r;float d;float w=uSize/12.;float g=mix(.0005,.009,gap);
 if(rows<.5){Cel c=cell(u+.008*A.xy,ivec2(12),.70,9);r=r4(c.id,11);to=-c.to;vec2 o=rot(r.x*6.28)*to;o.x*=1.12+.30*(r.y-.3);float in1=c.edge;float in2=.66+.10*r.z-length(o);d=(min(in1,in2)-.05*exp(-9.*abs(in1-in2)))*w-g+.005;}
 else{vec2 q=u*12.+.040*A.yz;int row=((int(floor(q.y))%12)+12)%12;vec3 l=lengths(q.x+7.*r1(ivec2(0,row),13),12,.62,row,17);vec2 f=vec2(l.x,fract(q.y));r=r4(ivec2(int(l.z),row),19);to=f-.5;vec2 o=abs(to*2.);float e2=(1.-pow(pow(o.x,3.4)+pow(o.y,3.4),.294))*.5*w*min(l.y,1.1)-g*.5;d=mix(rimOf(to*2.,vec2(l.y,1.)*w,g*.5,.018),e2,.25+.75*round_)-.0030*r.x;}
 vec4 k=r4(ivec2(int(r.x*997.),int(r.y*997.)),21);float x=sat(d/mix(.018,.046,round_));float dome=1.-pow(1.-x,2.3);
 // The stone stands in the sand: it comes out where it is higher.
 float hs=.25+.52*dome+.08*(r.z-.5)+dot(to,k.xy-.5)*.20+.030*B.x+.012*C.x+min(d,0.)*9.;float mo=moss*1.25*smoothstep(-.55,.45,S.x+.35*A.w);float hj=.34+.030*S.w+.030*B.y+.022*C.y+.07*mo*(.7+.5*B.z)+.05*smoothstep(.2,.7,spots(u,ivec2(100),.30,.2,25))*(1.-sat(mo));
 float on=smoothstep(-.012,.026,hs-hj);
 vec3 st=k.z<.5?c_main:k.z<.76?mix(c_main,c_second,tones):mix(c_main,c_third,tones);st*=1.+tones*.42*(k.w-.5);st*=mix(vec3(1),vec3(1.06,1.,.93),tones*(r.w-.3));st*=1.+.07*A.y+.09*B.y+.07*C.w+.22*(sat(C.z-.35)-sat(-C.z-.35));st*=1.-.38*smoothstep(.1,1.1,S.z+.4*B.w);st*=mix(.58,1.04,smoothstep(.0,.30,hs-hj+.05*B.z));
 vec3 j=c_joint*(1.+.20*C.y+.14*B.y+.10*S.y);j=over(j,c_main*1.05,.6*smoothstep(.2,.7,spots(u,ivec2(100),.30,.2,25)));j=mix(j,c_moss*(1.+.40*B.z+.45*C.x),sat(mo*1.3));st=over(st,c_moss*(1.+.4*C.x),.8*mo*smoothstep(.16,.02,hs-hj+.05*B.z));
 s.col=mix(j,st,on);s.h=mix(hj,hs,on);s.rough=mix(.95,mix(.82,.46,worn*smoothstep(.55,1.,dome))+.05*B.w+.04*C.w,on);s.ao=mix(.72,1.,smoothstep(.0,.25,abs(hs-hj)));
}
