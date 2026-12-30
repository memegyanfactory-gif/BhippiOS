//! name: Profiled sheet
//! kind: metals
//! about: Sheet metal pressed into a profile: round waves, square ribs, slats of a shutter, the side of a container.
//! size: 0.9
//! deep: 0.018
//! lay: up
//! set shape 0 0..3 0 waves, 1 square ribs, 2 slats, 3 sheet with seams
//! set count 0.4 0..1 How many over the tile
//! set screws 0.6 0..1 Screws with washers
//! set dents_ 0.3 0..1 Dents and bumps
//! set polish 0.45 0..1 Dull or bright
//! set metal_ 1 0..1 Bare metal (1) or painted (0)
//! color main #b9bcbf The sheet
//! color screw #8f9194 Screws
void surface(vec2 u,inout Surf s){
 int n=int(mix(4.,16.,count)+.5);int kind=int(shape+.5);float slow=fbm(bend(u,ivec2(3),3,.5,3),ivec2(3),5,.6,5);float fine=fbm(u,ivec2(130),3,.8,7);
 float x=kind==2?u.y:u.x;float p=x*float(n);float f=fract(p);int id=int(floor(p));float h=.5;float turn=0.;
 if(kind==0){h=.5+.5*cos(f*6.2831853);}
 else if(kind==1){float a=abs(f-.5)*2.;h=smoothstep(.40,.60,a);h=mix(h,h+.0,1.)*.92+.03*step(.62,a)*smoothstep(.70,.76,a)*(1.-smoothstep(.84,.90,a));}
 else if(kind==2){float a=f;h=.18+.78*sq(sin(3.14159*clamp((a-.07)/.90,0.,1.)))*(.55+.45*sat(1.-a*.6));h*=smoothstep(0.,.06,a)*smoothstep(1.,.95,a);}
 else{float e=min(f,1.-f)/float(n);h=.35+.60*(1.-smoothstep(.0045,.0085,e))*smoothstep(-.001,.0022,abs(e-.0012)+.0012);}
 float dent=0.;if(dents_>0.){float a=smoothstep(.0,.9,spots(bend(u,ivec2(5),2,.3,11),ivec2(5),.45*dents_,.25,13));dent=.16*a*a+.035*dents_*fbm(u,ivec2(4),3,.5,15);}
 float flute=kind==3?.0:1.;float head=0.;float washer=0.;float around=0.;
 if(screws>0.&&kind!=2){ivec2 g=ivec2(n,3);vec2 q=u*vec2(g);if(kind==0||kind==3)q.x+=(kind==3?0.:.0);ivec2 c=ivec2(floor(q+.5));vec2 d=(q-vec2(c))/vec2(g)*uSize;vec4 r=r4(wr(c,g),17);if(r.x<screws){float l=length(d+(r.yz-.5)*.004);washer=1.-smoothstep(.0092,.0100,l);head=1.-smoothstep(.0046,.0054,max(abs(d.x)*.866+abs(d.y)*.5,abs(d.y))+.0006*(r.w-.5));around=exp(-max(l-.009,0.)*90.);}}
 s.metal=max(metal_,head);s.h=h*.86-dent+.05*washer+.10*head+.002*fine;
 vec3 col=c_main*(1.+.05*slow+.02*fine);col=mix(col,c_screw,max(head,washer*.6));col*=1.-.22*around*(1.-washer);
 float hair=scratch(u,ivec2(9),.9,.005,.3,3.,19);s.col=col;s.rough=mix(.62,.20,polish)+.09*slow+.04*fine+.10*hair-.05*head;s.ao=1.-.25*around*(1.-washer);
}
