//! name: Cut pile
//! kind: cloth
//! about: Thread ends standing close: carpet, velvet, corduroy.
//! size: 0.2
//! deep: 0.004
//! lay: own
//! needs cloth_tools
//! set tufts 76 20..260 Tufts across a tile
//! set tuft_ 0.6 0..1 How far single tufts show
//! set ribs 0 0..90 Ribs across a tile (corduroy; 0 none)
//! set groove 0.28 0.1..0.6 Room between the ribs
//! set stroke 0.5 0..1 Trodden or stroked this way and that
//! set mixed 0.3 0..1 Tufts of other tones
//! set fine_ 0.6 0..1 Coarse or fine fibres
//! set worn 0.0 0..1 Rubbed flat on the high places
//! color main #7d7264 The pile
//! color second #a0957f Another tone
//! color dark #3a332a Down between it
//! look sheen=0.45
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),4+Z0,.55,3);float lie=smoothstep(-.35,.35,fbm(bend(u,ivec2(3),3+Z0,.8,5),ivec2(2,3),3+Z0,.55,7))-.5;int nt=int(tufts);vec2 q=u+.35*vec2(gn(u,ivec2(nt/2),9),gn(u,ivec2(nt/2),11))/float(nt);
 float h;float fib;vec3 c;float rib=1.;int k=int(ribs+.5);
 float f1=fbm(u,ivec2(int(mix(260.,700.,fine_))),2+Z0,.8,13);
 if(k>0){// ribs run up the cloth; each is a round brush of short ends
  float x=u.x*float(k)+.05*gn(u,ivec2(k,14),15);float f=fract(x)-.5;float half_=.5-groove*.5;float z=abs(f)/half_;rib=z<1.?sqrt(1.-z*z*z):0.;int id=int(floor(x))%k;float comb=n1(u.y*float(nt)*2.6+.7*z*sign(f)+3.*r1(ivec2(id,1),17),int(float(nt)*2.6),id,19)-.5;float comb2=n1(u.y*float(nt)*6.,nt*6,id+99,21)-.5;
  float base=.5+.5*gn(u,ivec2(nt*3,nt*2),23);h=rib>0.?.22+.62*rib+.07*comb+.03*f1:.10+.05*base;fib=.55*comb+.45*comb2+.35*f1;c=mix(c_dark*(.7+.5*base),c_main,smoothstep(.05,.75,rib));c=mix(c,c_second,sat(worn*smoothstep(.72,1.,rib)*(.6+.8*slow+.6*comb)));c*=1.+.34*fib+.10*(r1(ivec2(id,2),25)-.5);}
 else{Cel a=cell_(q,ivec2(nt),.85,27);vec4 r=r4(a.id,29);float e=1.-smoothstep(.12,.78,a.f1);vec2 way=a.to+vec2(.22*lie+.1*(r.x-.5),.16);float ang=atan(way.y,way.x);float ray=n1((ang/6.2831853+.5)*17.,17,a.id.x*31+a.id.y,31)-.5;
  fib=.55*ray*smoothstep(.05,.35,a.f1)+.55*f1;h=.30+tuft_*(.30*e+.10*(r.y-.5))+(1.-tuft_)*.4+.10*fib;c=mix(c_main,c_second,smoothstep(1.-mixed,1.-mixed+.25,r.z+.12*fib));c*=1.+.16*(r.w-.5)+.42*fib;c=mix(c_dark,c,mix(1.,.45+.55*e,tuft_));}
 c*=1.+stroke*.34*lie+.08*slow;s.col=c;s.h=sat(h);s.rough=.95-.06*lie*stroke;s.ao=mix(1.,mix(.55,1.,smoothstep(.15,.6,h)),k>0?1.:tuft_);s.spec=.5;
}
