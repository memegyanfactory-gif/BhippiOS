//! name: Loops of yarn
//! kind: cloth
//! about: Small loops and curls close together: terry towel, loop carpet, boucle, teddy.
//! size: 0.08
//! deep: 0.0025
//! lay: own
//! needs cloth_tools
//! set count 34 8..90 Loops across a tile
//! set order 0.5 0..1 Every way, or in rows
//! set long_ 0.75 0.3..1 Round or long loops
//! set thick 0.20 0.05..0.45 Thin or thick yarn
//! set bow 0.7 0..1.6 Straight or curled
//! set layers_ 6 2..9 How close they stand
//! set plies 0.5 0..1 How far the plies show
//! set mixed 0.2 0..1 Loops of the other colours
//! set fuzz 0.4 0..1 Fluff
//! color main #d8d2c6 The yarn
//! color second #bdb3a2 Another tone
//! color dark #6b6254 Down between them
//! look sheen=0.3
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),4+Z0,.55,3);float fib=fbm(u,ivec2(int(count)*7),2+Z0,.8,5);float h=.31+.05*fib;vec3 col=mix(c_dark,c_main,.22+.12*fib)*(.98+.16*fib);vec4 best=vec4(0);float ply=0.;
 for(int k=0;k<9+Z0;k++){if(float(k)>=layers_)break;int n=int(count)+(order>.6?0:(k%3)*2);vec4 w=curl_(u+(order>.6?vec2(float(k%2),float(k/2))*.5/float(n)+vec2(0,.25*float(k%2))/float(n):vec2(.37,.19)*float(k)),ivec2(n),long_,thick,1.571,mix(6.283,.5,order),bow,mix(.85,.30,order),11+k*7);
  if(w.x>0.){float z=.10+.62*w.x+.16*float(k)/layers_;if(z>h){h=z;best=w;}}}
 if(best.x>0.){vec2 y=plied(best.y*long_/thick*.5+best.w*9.,best.z,int(best.w*97.),7);ply=y.x;
  col=best.w<mixed?c_second:c_main;col*=1.+plies*(.30*(y.x-.7)+.26*y.y)+.05*fib+.14*(fract(best.w*7.3)-.5);col=mix(c_dark,col,smoothstep(.12,.62,h)*.8+.2);h+=plies*(.05*(y.x-.6)+.02*y.y);}
 float hair=fuzz>.01?fuzz*fuzz_(u,30,.020,81):0.;col=mix(col,c_main*1.12,.5*hair);col*=1.+.09*slow;
 s.col=col;s.h=sat(h*.92+.006*fib+.03*hair);s.rough=.94;s.ao=mix(.72,1.,smoothstep(.28,.62,h));s.spec=.5;
}
