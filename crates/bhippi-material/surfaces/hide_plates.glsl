//! name: Plates and wrinkles
//! kind: leather
//! about: Hide in plates side by side: crocodile, lizard beads, the wrinkled skin of elephants.
//! size: 0.24
//! deep: 0.003
//! needs cloth_tools
//! set count 10 3..90 Plates across a tile
//! set tall 0.8 0.4..1.6 Broad or long plates
//! set jumble 0.35 0..1 In rows or anyhow
//! set wide 0.10 0.02..0.35 Room between them
//! set dome 0.7 0..1 Flat or round
//! set flank 0.5 0..1 Big in the middle, small at the sides
//! set fine_ 0.3 0..1 Smaller wrinkles on them
//! set pits 0.2 0..1 Pits and pores
//! set tones 0.4 0..1 How far they differ
//! set shine 0.6 0..1 Matt to polished
//! color main #4a3322 The plates
//! color second #2c1c12 Other plates and clouds
//! color deep #120b07 Between them
//! color high #7d5c3e Where it is rubbed
void surface(vec2 u,inout Surf s){
 vec2 v=u;v.x+=flank*.115*sin(6.2831853*u.x+.35*gn(u,ivec2(2),1));int nx=int(count);ivec2 n=ivec2(nx,max(int(float(nx)/tall),2));vec2 q=bend(v,ivec2(nx),3+Z0,.10+.30*jumble,3);Cel a=cell_(q,n,jumble,5);vec4 r=r4(a.id,7);float slow=fbm(u,ivec2(3),4+Z0,.55,9);float mid=fbm(u,ivec2(26),3+Z0,.65,11);float mic=fbm(u,ivec2(230),2+Z0,.8,13);
 float w=wide*(.55+.9*fb(u,ivec2(nx),2+Z0,.5,15));float e=sat((a.edge-w*.35)/.42);float round_=1.-pow(1.-e,mix(9.,2.4,dome));float gap=1.-smoothstep(w*.4,w*1.4,a.edge);
 float f2=0.;float net=0.;if(fine_>.01){Cel b=cell_(bend(u,ivec2(nx*4),2+Z0,.5,17),ivec2(n*5),1.,19);net=1.-smoothstep(.02,.20,b.edge);vec2 k=bend(u,ivec2(6),3+Z0,.7,21);f2=pow(1.-min(abs(gn(k,ivec2(nx*2,nx*5),23))*4.,1.),2.);}
 float pit=pits>.01?smoothstep(.3,.8,spots(u,ivec2(nx*6),.35*pits,.4,25)):0.;float h=.14+.70*round_*(.88+.24*(r.x-.5))-fine_*(.14*net+.16*f2)*(.4+.6*round_)-.12*pit+.015*mic+.02*mid;
 float mark=smoothstep(-.1,.5,slow+.9*tones*(r.y-.5));vec3 c=mix(c_main,c_second,mark*tones);c*=1.+tones*.34*(r.z-.5)+.09*mid+.06*mic;c=mix(c,c_deep,sat(fine_*(.42*net+.36*f2)+.5*pit));c=mix(c,c_high,smoothstep(.55,.95,round_)*smoothstep(-.3,.7,slow+.4*mid)*.40);c=mix(c,c_deep,gap*.85);
 s.col=c;s.h=sat(h);s.rough=mix(.82,.22,shine)+.30*gap+.10*fine_*net+.05*mid+.03*mic;s.ao=mix(1.,.66,gap)*(1.-.18*fine_*net);
}
