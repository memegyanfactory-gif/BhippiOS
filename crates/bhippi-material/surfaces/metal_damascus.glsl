//! name: Damascus steel
//! kind: metals
//! about: Two steels welded in many layers, ground and etched: flowing bright and dark lines.
//! size: 0.16
//! deep: 0.00006
//! lay: grain
//! set lines 0.5 0..1 How many layers
//! set wild 0.55 0..1 Calm or twisted
//! set etched 0.7 0..1 How dark the etched steel is
//! color main #c3c4c5 Bright steel
//! color dark #4d4e52 Etched steel
void surface(vec2 u,inout Surf s){
 float R=floor(mix(14.,46.,lines));vec2 q=u+wild*.085*vec2(fbm(u,ivec2(3),3,.5,3),fbm(u,ivec2(3),3,.5,5));float t=R*q.y+wild*(3.4*gn(q,ivec2(3,2),7)+2.1*gn(q,ivec2(6,4),9)+.7*gn(q,ivec2(13,9),11));
 float f=abs(fract(t)-.5)*2.;float mine=r1(ivec2(int(floor(t)),1),13);float a=smoothstep(.36,.62,f+.18*(mine-.5));float fine=gn(u,ivec2(6,420),15)*.6+gn(u,ivec2(12,250),17)*.4;float grain=fbm(u,ivec2(150),2,.8,19);
 float dark=(1.-a)*etched;s.metal=1.;s.col=mix(c_main,c_dark,dark*(.78+.22*mine))*(1.+.05*fine+.05*grain);s.h=.5+.40*(a-.5)+.04*fine;s.rough=mix(.20,.46,dark)+.05*grain+.03*fine;
}
