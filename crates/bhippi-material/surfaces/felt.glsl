//! name: Felt, fleece and suede
//! kind: cloth
//! about: Pressed or brushed fibres, thousands of them every way: felt, blankets, suede.
//! size: 0.08
//! deep: 0.0010
//! lay: own
//! needs cloth_tools
//! set fluff 0.5 0..1 Flat and pressed, or loose
//! set fine_ 0.5 0..1 Coarse or fine fibres
//! set stroke 0.2 0..1 Brushed this way and that
//! set pills 0.15 0..1 Little knots
//! set mixed 0.35 0..1 Fibres of other tones
//! color main #6d6a66 The fibres
//! color light #a29e97 Light ones
//! color dark #35332f Dark ones
//! look sheen=0.45
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),4+Z0,.55,3);float lump=fbm(bend(u,ivec2(12),2+Z0,.5,5),ivec2(18),3+Z0,.6,7);float m1=mat_(u,mix(200.,420.,fine_),18.,9);float m2=mat_(u+.37,mix(110.,230.,fine_),14.,51);
 float h=.36+.10*lump*fluff+.11*m1+.09*m2;vec3 col=c_main*(1.+.42*m1+.20*m2);float who=0.;
 // Single fibres that have come loose lie on top, curled.
 for(int k=0;k<5+Z0;k++){float a=float(k);if(a>=1.5+4.*fluff)break;vec4 w=curl_(u+vec2(.37,.19)*a,ivec2(mix(16.,34.,fine_)+a*3.),1.05,mix(.020,.030,fluff),0.,6.283,1.1,.85,71+k*7);
  if(w.x>0.){float z=h+(.015+.045*fluff)*w.x*(1.-w.y*w.y);float t=sqrt(1.-w.z*w.z);col=mix(col,(w.w<.5+.5*(1.-mixed)?c_main*1.12:w.w<.9?c_light:c_dark)*(.75+.35*t),.75*t);h=max(h,z);who=w.w;}}
 float st=smoothstep(-.25,.25,fbm(bend(u,ivec2(3),3+Z0,.7,13),ivec2(3,4),3+Z0,.5,15))-.5;float pill=pills>.01?smoothstep(.15,.8,dots_(u,ivec2(20),.35*pills,.3,17)):0.;
 float odd=smoothstep(.30,.75,mat_(u+.71,mix(90.,190.,fine_),20.,91));col=mix(col,m2>0.?c_light:c_dark,odd*mixed*.55);
 col*=1.+.10*slow+.20*st*stroke+.05*lump;s.col=col;s.h=sat(h+.10*pill+.02*st*stroke);s.rough=.95;s.ao=mix(.6,1.,smoothstep(.16,.42,h));s.spec=.45;
}
