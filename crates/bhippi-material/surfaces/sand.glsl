//! name: Sand
//! kind: ground
//! about: Wind or water has drawn ripples in it; every grain has its own tone.
//! size: 1.2
//! deep: 0.016
//! set ripples 0.6 0..1 Ripples
//! set wild 0.5 0..1 Straight or wild
//! set grains 0.6 0..1 Grains
//! set shells 0.15 0..1 Bits of shell and stone
//! set damp 0.0 0..1 Damp in the hollows
//! color main #c9a878 The sand
//! color dark #8d6b45 Dark grains
//! color light #e6d1ab Pale grains
void surface(vec2 u,inout Surf s){
 vec2 q=u+wild*.055*vec2(fbm(u,ivec2(2),4,.5,3),fbm(u,ivec2(2),4,.5,5));float w=q.y*11.+wild*.75*gn(u,ivec2(3,2),7)*1.6;float f=fract(w);float crest=f<.68?smoothstep(0.,.68,f):1.-smoothstep(.68,1.,f);crest=mix(crest,.5,.55*smoothstep(.1,.8,fbm(u,ivec2(4),3,.5,9)));
 float slow=fbm(u,ivec2(3),5,.55,11);float fine=fbm(u,ivec2(240),2,.9,13);float grit=r1(ivec2(floor(u*900.)),15);float mid=fbm(u,ivec2(40),4,.65,17);
 vec3 col=c_main*(1.+.08*slow+.06*mid);col=mix(col,c_dark,grains*.42*smoothstep(.80,.98,grit));col=mix(col,c_light,grains*.45*smoothstep(.22,.02,grit));col*=1.+.10*(crest-.5)*ripples;
 float h=.30+.42*ripples*crest+.10*slow+.03*mid+.020*fine*grains+.012*(grit-.5)*grains;float bit=smoothstep(.25,.6,spots(bend(u,ivec2(30),2,.3,19),ivec2(34),.30*shells,.2,21));vec4 r=r4(ivec2(floor(u*34.)),23);
 col=mix(col,mix(c_light*1.15,c_dark*.7,step(.6,r.x)),bit);h+=.05*bit;float wet=damp*smoothstep(.55,.15,h+.08*slow);col*=1.-.52*wet;
 s.col=col;s.h=h;s.rough=mix(.94,.38,wet)-.3*bit;s.spec=1.+.6*smoothstep(.985,1.,grit)*grains;
}
