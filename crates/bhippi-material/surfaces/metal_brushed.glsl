//! name: Brushed metal
//! kind: metals
//! about: Fine parallel lines from an abrasive belt, a few strays across them.
//! size: 0.3
//! deep: 0.00005
//! set lines 0.7 0..1 How deep the lines are
//! set coarse 0.4 0..1 Some lines much wider than others
//! set stray 0.25 0..1 Scratches across the lines
//! set smears 0.2 0..1 Finger marks
//! color main #bfc1c4 The metal
//! look aniso=0.75
void surface(vec2 u,inout Surf s){
 float w=.0016*fbm(u,ivec2(3,5),2,.5,5);vec2 q=u+vec2(0,w);
 float l=.42*gn(q,ivec2(2,420),11)+.36*gn(q,ivec2(5,260),12)+.30*gn(q,ivec2(9,500),13);
 float g=gn(q,ivec2(1,90),17)*.6+gn(q,ivec2(3,46),19)*.5;
 float str=scratch(u,ivec2(6),.95,.005,.5,3.2,31)+.7*scratch(u+.4,ivec2(13),.9,.009,.2,5.,33);
 float smear=smoothstep(.1,.8,fbm(bend(u,ivec2(4),3,.6,8),ivec2(6),5,.6,21));
 s.metal=1.;s.col=c_main*(1.+.05*l*lines+.04*g*coarse-.04*smear*smears);
 s.h=.5+.36*l*lines+.25*g*coarse*lines-.3*str*stray;
 s.rough=.26+.07*l*lines+.05*g*coarse+.12*str*stray+.12*smear*smears;
}
