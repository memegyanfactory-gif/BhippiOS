//! name: Rust
//! kind: metals
//! about: Iron eaten by weather: it starts in points, grows into blotches with orange rims, runs down, and ends as dark crust that lifts off.
//! size: 0.7
//! deep: 0.0022
//! lay: up
//! set spread 1.0 0..1 A few points, or all of it
//! set powder 0.45 0..1 Fresh orange powder
//! set flakes 0.35 0..1 Crust that lifts off
//! set pits 0.45 0..1 Eaten holes
//! set streaks 0.35 0..1 Run down with the rain
//! color main #573829 Old rust
//! color light #8a5a3a Fresh rust
//! color dark #2b201d Dark crust
void surface(vec2 u,inout Surf s){
 float slow=fbm(bend(u,ivec2(3),3,.6,3),ivec2(3),6,.58,5);float mid=fbm(bend(u,ivec2(18),2,.4,7),ivec2(16),5,.72,9);float fine=fbm(u,ivec2(110),4,.85,13);float grit=vn(u,ivec2(460),15);
 // Points that it started from, big ones and many small ones round them.
 vec2 q=bend(u,ivec2(24),4,.55,17);float a=spots(q,ivec2(7),.8,.10,19);float b=spots(q+.31,ivec2(15),.75,.10,21);float c=spots(q+.17,ivec2(34),.65,.12,23);float d=spots(q+.57,ivec2(77),.55,.15,25);
 float grown=max(max(a*1.10,b*.92),max(c*.74,d*.56));
 // Rain carries it down: thin runs that begin at the blotches.
 vec2 o=u+vec2(.0025*gn(u,ivec2(30,6),27),0);float run=max(spots(o+vec2(.31,.335),ivec2(15),.75,.10,21),.8*spots(o+vec2(0,.05),ivec2(7),.8,.10,19));run=smoothstep(.12,.75,run);
 run*=streaks*sat(.42+.9*gn(u,ivec2(110,3),29)+.5*gn(u,ivec2(230,6),31));
 float cover=sat(spread*1.15-.60+.9*smoothstep(.82,1.,spread)+grown*.88+.34*slow*(.35+.65*spread)+.13*mid+.10*fine+.10*(grit-.5));float there=smoothstep(.40,.60,cover);
 // A bloom of orange dust round every place, thin and grainy.
 float wide=max(spots(q,ivec2(7),.8,.62,19),.85*spots(q+.31,ivec2(15),.75,.62,21));
 float bloom=smoothstep(.05,.95,wide*(1.3+.5*mid)+.35*slow-.35*(1.-spread))*(.18+.62*smoothstep(-.5,.7,fine+.9*(grit-.5)));
 // Inside: dark crust in the old middle, brown, orange at the young rim.
 float age=sat(.46+.62*slow+.34*mid+.26*grown*(1.-.5*spread)+.12*fine);vec3 col=mix(c_light,c_main,smoothstep(.12,.50,age));col=mix(col,c_dark,smoothstep(.55,.98,age+.10*mid)*.92);
 float pow_=powder*smoothstep(.30,.95,.42-.55*slow+.55*mid+.35*fine);col=mix(col,c_light*(1.+.16*mid),.80*pow_);col=mix(col,c_light*vec3(1.18,1.22,1.15),.35*powder*smoothstep(.6,1.,pow_+.3*grit));
 Cel k=cel(bend(u,ivec2(22),4,.8,33),ivec2(17),1.,35);float plate=flakes*smoothstep(.50,.62,r1(k.id,37)*.75+.40*age)*there;float rim=smoothstep(.0,.05,k.edge);float lift=plate*rim;
 float hole=there*smoothstep(.12,.75,spots(bend(u,ivec2(40),2,.4,39),ivec2(46),.34*pits,.03,41))*.8;
 col=mix(col,c_dark*.75,.45*hole);col*=mix(1.,.62,plate*(1.-rim));float crumb=fbm(u,ivec2(230),3,.9,47);col*=1.+.20*fine+.16*mid+.30*(grit-.5)+.14*crumb;col=mix(col,col*vec3(1.10,1.12,.92),smoothstep(.2,.9,fbm(u,ivec2(6),4,.7,45)));
 float thin=(1.-there)*max(run,bloom);vec3 stain=mix(c_light,c_main,.40+.25*mid)*(1.+.12*fine);
 s.col=mix(stain,col,there);s.alpha=max(there,thin*.72);
 s.h=.40+there*(.14+.10*slow+.13*mid+.11*fine+.07*grit+.05*crumb+.16*lift-.30*hole)-.10*(1.-there);s.rough=mix(.80,.93,sat(pow_+.3*fine))-.14*plate*rim*(1.-pow_);s.spec=mix(.9,.5,sat(pow_));s.ao=1.-.35*hole;
}
