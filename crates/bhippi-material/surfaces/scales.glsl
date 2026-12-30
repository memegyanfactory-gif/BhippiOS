//! name: Scales
//! kind: leather
//! about: Snake, fish, crocodile or dragon: plates that lie over each other or side by side.
//! size: 0.2
//! deep: 0.0016
//! set over 0.7 0..1 Side by side (0) or over each other (1)
//! set count 0.5 0..1 Big or small
//! set tones 0.6 0..1 Marks in the hide
//! set shine 0.6 0..1 Matt to gloss
//! color main #6f7146 The scales
//! color second #2f2f1c Marks
//! color deep #1b1a12 Between them
void surface(vec2 u,inout Surf s){
 float fine=fbm(u,ivec2(130),3,.75,3);float slow=fbm(bend(u,ivec2(3),3,.6,5),ivec2(3,5),4,.55,7);float h=0.;vec4 r=vec4(0);float edge=0.;vec2 in_=vec2(0);
 if(over>.5){int nx=int(mix(7.,22.,count));nx+=nx%2;ivec2 n=ivec2(nx,nx*2);vec2 p=u*vec2(n);
  for(int j=2;j>=-1;j--){int row=int(floor(p.y))+j;float off=.5*float(((row%2)+2)%2);float x=p.x+off;ivec2 c=ivec2(int(floor(x)),row);vec2 q=vec2(fract(x)-.5,p.y-float(row));// the tip hangs down
   float d=length(vec2(q.x*1.02,(q.y-.95)*.52))-.50;if(d<0.&&q.y<2.){float z=.30+.55*smoothstep(2.1,-.1,q.y)*1.;z+=.10*sqrt(sat(-d*3.))-.05*abs(q.x);z=z;if(z>h){h=z;r=r4(wr(c,n),9);edge=-d;in_=q;}}}
  h=h*.85;}
 else{int n=int(mix(9.,26.,count));Cel a=cel(bend(u,ivec2(n),2,.25,11),ivec2(n,n*3/2),.6,13);r=r4(a.id,15);edge=a.edge*.8;in_=a.to;h=.25+.6*(1.-pow(1.-sat(edge*2.6),2.6))+.06*(r.x-.5);}
 float mark=smoothstep(.05,.35,slow+.35*(r.y-.5))*tones;vec3 col=mix(c_main,c_second,mark)*(1.+.30*(r.z-.5)+.10*fine);float keel=exp(-sq(in_.x*14.))*step(.5,over)*.05;
 col=mix(c_deep,col,smoothstep(.0,.075,edge));s.col=col;s.h=sat(h+keel+.012*fine);s.rough=mix(.75,.22,shine)+.05*fine;s.ao=mix(.55,1.,smoothstep(0.,.10,edge));
}
