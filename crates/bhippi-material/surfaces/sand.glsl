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
 vec2 w=waves(u+vec2(0,.006*wild*b.x),ivec2(5),14.,.35+.75*wild,.25+.75*wild,31);float f=w.x;float crest=f<.70?pow(f/.70,1.35):1.-smoothstep(.70,1.,f);float much=ripples*(.62+.38*smoothstep(-.7,.4,a.y))*smoothstep(.10,.55,w.y);
 float h=.42+much*.50*(crest-.5)+.16*a.w*(1.-.5*ripples)+.030*b.x+.015*c.x;
 if(dents_>.01){float d=dents(u+.016*a.xy+.004*b.xy,ivec2(7),1.,7.,11);float q=dents(u+.006*b.zw,ivec2(17),1.,7.,13);h+=dents_*(1.35*(sat(d+.15)-.24)+.45*(sat(q+.15)-.24)+.07*b.y);}
 float grit=r1(ivec2(floor(u*1100.)),15);float grit2=r1(ivec2(floor(u*620.+.5)),17);vec3 col=c_main*(1.+.10*a.z+.06*b.y+.06*c.y);col=over(col,c_dark,grains*.42*smoothstep(.80,.99,grit)+grains*.22*smoothstep(.86,1.,grit2));col=over(col,c_light,grains*.42*smoothstep(.20,.01,grit));col=over(col,c_dark,.16*much*smoothstep(.55,.1,crest)*smoothstep(-.3,.6,a.w));
 float bit=0.;if(shells>.01){bit=smoothstep(.15,.5,spots(u+.004*b.xy,ivec2(40),.26*shells,.12,19));vec4 r=r4(ivec2(floor(u*40.)),23);col=over(col,r.x<.6?c_light*1.12:c_dark*.8,.9*bit);h+=.05*bit;}
 float wet=sat(damp*(1.25+.5*a.x-.9*(h-.42)*2.));col*=mix(vec3(1),vec3(.50,.47,.44),wet);float pool=smoothstep(.90,1.06,wet);
 s.col=col;s.h=h+.014*(grit-.5)*grains*(1.-pool);s.rough=mix(mix(.94,.50,wet),.12,pool)-.3*bit;s.spec=1.+.8*smoothstep(.985,1.,grit)*grains;
}
