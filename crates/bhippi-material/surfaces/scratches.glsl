//! name: Scratches
//! kind: wear
//! about: Only the scratches, long and short, deep and fine. Made to lie over something else and let what is under it show.
//! size: 0.5
//! deep: 0.00035
//! set much 0.5 0..1 How many
//! set deep_ 0.4 0..1 Some of them deep
//! set order 0.2 0..1 Every way, or all one way
//! color main #b9bbbd What shows in them
void surface(vec2 u,inout Surf s){
 float fan=mix(6.28,.5,order);float a=scratch(u,ivec2(4),.98,.0045,.5,fan,3)*step(.0,much);float b=scratch(u+.31,ivec2(7),.95,.0060,.4,fan,5)*smoothstep(.1,.35,much);float c=scratch(u+.13,ivec2(12),.95,.0085,.6,fan,7)*smoothstep(.25,.55,much);float d=.8*scratch(u+.57,ivec2(21),.95,.012,.3,fan,9)*smoothstep(.35,.75,much);float e=.7*scratch(u+.77,ivec2(37),.9,.016,.3,fan,11)*smoothstep(.45,.95,much);
 float g=deep_*scratch(u+.43,ivec2(3),.98,.0100,.5,fan,13);float t=max(max(max(a,b),max(c,d)),max(e,g*1.3));s.col=c_main;s.h=.8-.55*t-.3*g;s.rough=.42;s.alpha=smoothstep(.16,.60,t);
}
