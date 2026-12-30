//! name: Tiles
//! kind: ceramics
//! about: Glazed tiles set in grout, each one tilted a hair, so that every one mirrors something else.
//! size: 0.9
//! deep: 0.0028
//! set count 0.35 0..1 How many tiles
//! set long_ 0.0 0..1 Square, or long as in a metro station
//! set shift 0.0 0..1 Rows moved by a half
//! set joint 0.35 0..1 How wide the joints are
//! set tones 0.25 0..1 How different the tiles are
//! set wave 0.4 0..1 Hand made and wavy
//! set crackle 0.0 0..1 Fine net of cracks in the glaze
//! set checks 0.0 0..1 Every second one in the other colour
//! set dirt 0.25 0..1 Dirt in the joints
//! color main #e6e4dd The tiles
//! color second #2b3f4c The other colour
//! color grout #b7b2a8 Grout
//! look coat=1 coat_rough=0.03
void surface(vec2 u,inout Surf s){
 int c=int(mix(4.,20.,count)+.5);c+=c%2;ivec2 n=ivec2(long_>.5?max(c/2,2):c,c);if(long_>.5&&n.x%2==1)n.x+=1;Block b=block(u,n,shift>.5?.5:0.,vec2(uSize));vec4 r=r4(b.id,3);vec4 k=r4(b.id,5);
 float g=mix(.0008,.0050,joint);float fine=fbm(u,ivec2(150),3,.8,7);float rim=rimOf(b.in_,b.size,g,.0022)+.00025*fine;float in_=smoothstep(-.0002,.0009,rim);float edge=1.-pow(1.-sat(rim/.0045),2.4);
 float w=wave*(.30*fbm(u,ivec2(max(n.x,n.y)),3,.5,9)+.25*dot(b.in_,r.xy-.5))+.10*dot(b.in_,k.xy-.5);
 bool other=checks>.01&&((b.id.x+b.id.y)%2==1);vec3 col=other?mix(c_main,c_second,checks):c_main;col*=1.+tones*.55*(r.z-.5);col*=1.+tones*.12*fbm(u,ivec2(18),4,.6,11);col=mix(col,col*.72,(1.-edge)*.6);
 float net=0.;if(crackle>.01){Cel q=cel(bend(u,ivec2(50),3,.4,13),ivec2(n.x*9,n.y*9),1.,15);net=crackle*(1.-smoothstep(.01,.05,q.edge));col*=1.-.5*net;}
 float grime=dirt*smoothstep(-.4,.7,fbm(u,ivec2(6),5,.65,17));vec3 gr=c_grout*(1.+.12*fine)*(1.-.7*grime);col=mix(col,col*.72,.35*grime*(1.-edge));
 s.col=mix(gr,col,in_);s.h=mix(.30+.05*fine,.62+.28*edge+.16*w-.03*net,in_);s.rough=mix(.92,.12+.05*net+.10*grime,in_);s.spec=1.;s.ao=mix(.7,1.,in_);s.glow=0.;s.alpha=1.;
 s.spec=mix(.0,1.,in_);
}
