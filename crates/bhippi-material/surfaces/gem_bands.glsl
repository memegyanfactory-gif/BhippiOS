//! name: Stone with bands
//! kind: gems
//! about: Malachite and agate: bands round many eyes, each band its own shade. Or the waves inside a shell.
//! size: 0.07
//! deep: 0.00004
//! set count 0.5 0..1 How many bands
//! set wild 0.5 0..1 How crooked they run
//! set bands 1.0 0..1 How clear they are
//! set lustre 0.0 0..1 Waves as in a shell
//! color main #0f6a4a The stone
//! color second #063a28 Dark bands
//! color line #052a1c The darkest ones
//! color light #4fae82 Light bands
//! look coat=1 coat_rough=0.03 coat_bump=0.2 ior=1.6
void surface(vec2 u,inout Surf s){
 float fine=fbm(u,ivec2(90),3,.7,7);float slow=fb(u,ivec2(3),4,.55,5);vec2 q=bend(u,ivec2(3),3,.10+.55*wild,9);
 float d=dents(q,ivec2(3),.8,4.5,11)+.04*fbm(u,ivec2(6),4,.55,13);float x=d*mix(5.,22.,count);float i=floor(x);float f=x-i;float r=r1(ivec2(int(i),7),17);float n=r1(ivec2(int(i)+1,7),17);float t=mix(r,n,smoothstep(.32,.68,f));t+=.14*sin(x*18.85+r*9.);
 vec3 b=ramp4(c_line,c_second,c_main,c_light,sat(t*1.12-.02));vec3 col=mix(mix(c_second,c_main,smoothstep(.2,.8,slow)),b,bands);float h=.5;
 if(lustre>0.){float y=fbm(bend(u,ivec2(2),3,.7,19),ivec2(3),4,.6,21);vec3 g=mix(vec3(.66,.86,.76),vec3(.92,.74,.80),.5+.5*sin(y*9.));col=mix(col,col*g*1.25,lustre*.8);h+=.30*y*lustre;}
 s.col=col*(1.+.04*fine);s.h=h;s.rough=.10;s.ao=1.;s.spec=1.;
}
