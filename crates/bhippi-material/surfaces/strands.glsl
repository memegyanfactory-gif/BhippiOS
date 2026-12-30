//! name: Blades and strands
//! kind: ground
//! about: Many thin things over each other: grass, straw, needles, hay, fur, long carpet.
//! size: 0.7
//! deep: 0.045
//! set long_blade 0.75 0..1 How long they are
//! set thick 0.35 0..1 How thick they are
//! set order 0.25 0..1 Every way, or all one way
//! set curl 0.5 0..1 Straight or curled
//! set dense 0.8 0..1 How close they stand
//! set fine_ 0.4 0..1 Few and big, or many and small
//! set odd 0.15 0..1 Dry or odd ones between
//! color root #26331a At the foot
//! color main #5b7d2f The blades
//! color tip #9fb45a At the tip
//! color odd #b39a5b Odd ones
//! color ground #2c2319 The ground under them
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),4,.55,3);float fine=fbm(u,ivec2(90),4,.7,5);float h=.06+.05*fine;vec3 col=c_ground*(1.+.4*fine);int base=int(mix(9.,30.,fine_));float ro=.95;
 for(int k=0;k<9;k++){if(float(k)>1.+8.*dense)break;int n=base+(k%3)*2+k/3;vec4 w=strand(u+vec2(.37,.19)*float(k),ivec2(n),mix(.5,1.35,long_blade),mix(.018,.085,thick),1.2,mix(6.283,.9,order),curl*2.2,11+k*9);
  if(w.x>0.){float lift=(float(k)+w.x)/10.;float round_=sqrt(1.-w.z*w.z);float taper=1.-smoothstep(.55,1.,w.y);if(abs(w.z)>mix(1.,.25,smoothstep(.45,1.,w.y)))continue;float z=.10+.62*lift+.16*sin(w.y*3.1416)*(.6+.4*w.w)+.035*round_;if(z>h){h=z;
    vec3 c=mix(c_root,c_main,smoothstep(.0,.45,w.y*.6+lift*.55));c=mix(c,c_tip,smoothstep(.45,1.,w.y)*.6*w.x);if(w.w<odd)c=mix(c,c_odd,.85);c*=.72+.55*fract(w.w*7.31);c*=1.+.10*slow+.14*(1.-abs(w.z)*2.)*.5;c*=mix(.45,1.08,lift);col=c;ro=.62;}}}
 s.col=col;s.h=sat(h);s.rough=ro;s.ao=mix(.35,1.,smoothstep(.08,.62,h));s.spec=.8;
}
