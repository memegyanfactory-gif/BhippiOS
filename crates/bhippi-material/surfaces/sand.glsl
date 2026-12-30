//! name: Sand
//! kind: ground
//! about: Every grain has its own tone. Wind draws ripples that bend, fork and end; feet leave dents; damp lies in the hollows.
//! size: 1.2
//! deep: 0.018
//! needs: stone_tools
//! set ripples 0.6 0..1 Ripples
//! set wild 0.5 0..1 Straight or wild
//! set dents_ 0.0 0..1 Trodden, full of dents
//! set grains 0.6 0..1 How different the grains are
//! set shells 0.15 0..1 Bits of shell and stone
//! set damp 0.0 0..1 Damp
//! color main #b39a78 The sand
//! color dark #755d43 Dark grains
//! color light #cfbc9c Pale grains
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.50,3);vec4 b=f4(u,ivec2(28),4,.60,23);vec4 c=f4(u,ivec2(260),2,.9,41);
 // Where the slow noise changes sign the rows are half a step off: they fork there.
 float w=u.y*12.+wild*(1.25*a.x+.10*b.x)+.5*wild*smoothstep(-.10,.10,a.z);float f=fract(w);float crest=f<.68?smoothstep(0.,.68,f):1.-smoothstep(.68,1.,f);float much=ripples*(.45+.55*smoothstep(-.7,.4,a.y));
 float h=.42+much*.42*(crest-.5)+.16*a.w*(1.-.5*ripples)+.030*b.x+.015*c.x;
 if(dents_>.01){Cel p=cell(u+.02*a.xy+.006*b.xy,ivec2(9),1.,11);vec4 r=r4(p.id,12);Cel q=cell(u+.008*b.zw,ivec2(23),1.,13);vec4 k=r4(q.id,14);float d=smoothstep(.62,.12,p.f1)*r.x-.35*smoothstep(.20,.05,abs(p.f1-.62))*r.y+.40*smoothstep(.55,.1,q.f1)*k.x*step(.4,k.y);h-=dents_*.40*d;}
 float grit=r1(ivec2(floor(u*1100.)),15);float grit2=r1(ivec2(floor(u*620.+.5)),17);vec3 col=c_main*(1.+.10*a.z+.06*b.y+.06*c.y);col=over(col,c_dark,grains*.42*smoothstep(.80,.99,grit)+grains*.22*smoothstep(.86,1.,grit2));col=over(col,c_light,grains*.42*smoothstep(.20,.01,grit));col=over(col,c_dark,.16*much*smoothstep(.55,.1,crest)*smoothstep(-.3,.6,a.w));
 float bit=0.;if(shells>.01){bit=smoothstep(.15,.5,spots(u+.004*b.xy,ivec2(40),.26*shells,.12,19));vec4 r=r4(ivec2(floor(u*40.)),23);col=over(col,r.x<.6?c_light*1.12:c_dark*.8,.9*bit);h+=.05*bit;}
 float wet=sat(damp*(1.25+.5*a.x-.9*(h-.42)*2.));col*=mix(vec3(1),vec3(.50,.47,.44),wet);float pool=smoothstep(.80,1.02,wet);
 s.col=col;s.h=h+.014*(grit-.5)*grains*(1.-pool);s.rough=mix(mix(.94,.52,wet),.16,pool)-.3*bit;s.spec=1.+.8*smoothstep(.985,1.,grit)*grains;
}
