//! name: Tiles
//! kind: ceramics
//! about: Glazed tiles set in grout, square, long or six-sided, each tilted a hair, so that every one mirrors something else.
//! size: 0.9
//! deep: 0.0032
//! lay: up
//! needs: stone_tools
//! set form 0.0 0..1 Square (0), long as in a metro station (0.5), six sides (1)
//! set count 0.35 0..1 How many tiles
//! set shift 0.0 0..1 Rows moved by a half
//! set joint 0.35 0..1 How wide the joints are
//! set tones 0.25 0..1 How different the tiles are
//! set wave 0.4 0..1 Hand made and wavy
//! set bevel 0.0 0..1 Broad slanting edges
//! set chips 0.0 0..1 Chipped, uneven edges
//! set crackle 0.0 0..1 Fine net of cracks in the glaze
//! set checks 0.0 0..1 Some of them in the other colour
//! set mixed 0.0 0..1 Every tile somewhere between the two colours
//! set matt 0.0 0..1 Glazed (0) or bare and matt (1)
//! set dirt 0.25 0..1 Dirt in the joints
//! color main #e0ded7 The tiles
//! color second #34454f The other colour
//! color clay #9a7a63 The clay under the glaze
//! color grout #a9a499 Grout
//! look coat=1 coat_rough=0.03 coat_bump=0.6
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.58,3);vec4 b=f4(u,ivec2(26),4,.62,23);vec4 c=f4(u,ivec2(220),2,.85,41);vec2 q=u+chips*.0016*b.xy;vec2 in_;ivec2 id;vec2 size;float d;float g=mix(.0007,.0042,joint);int odd=0;
 if(form>.75){int k=1+int(count*3.+.5);ivec2 n=ivec2(12,14)*k;size=vec2(uSize/float(n.x));vec2 p=q*vec2(n)*vec2(1.,.5);vec2 i=floor(p);vec2 f=p-i;vec2 e=vec2(1.,1.1547*2.*float(n.x)*.866/float(n.y)*.866*1.1547)*size;vec2 A=(f-vec2(step(.5,f.x),step(.5,f.y)))*e;vec2 B=(f-.5)*e;bool first=dot(A,A)<dot(B,B);in_=first?A:B;
  id=first?ivec2(i)+ivec2(step(.5,f.x),step(.5,f.y)):ivec2(i);id=wr(id,ivec2(n.x,n.y/2))+ivec2(0,first?0:500);vec2 o=abs(in_);d=.5*size.x-g-max(o.x,o.x*.5+o.y*.8660254);int row=2*(id.y%500)+(first?0:1);odd=((id.x-row/2-row)%3+3)%3==0?1:0;}
 else{int m=int(mix(4.,20.,count)+.5);m+=m%2;ivec2 n=form>.25?ivec2(max(m/2,2),m):ivec2(m);if(n.x%2==1)n.x+=1;vec2 p=q*vec2(n);p.x+=shift*.5*mod(floor(p.y),2.);vec2 i=floor(p);id=wr(ivec2(i),n);size=uSize/vec2(n);in_=(p-i-.5)*size;vec2 o=abs(in_)-.5*size+g+.0018;d=.0018-length(max(o,0.))-min(max(o.x,o.y),0.);odd=(id.x+id.y)%2;}
 vec4 r=r4(id,3);vec4 k=r4(id,5);d-=chips*(.0022*smoothstep(.1,1.,b.z+.3*c.x)+.0006*c.y);float on=smoothstep(-.0002,.0008,d);float soft_=1.-pow(1.-sat(d/.0040),2.4);float slope=bevel*(1.-sat(d/.011));
 float w=wave*(.22*b.w+.20*a.w+.30*dot(in_/size,r.xy-.5))+.10*dot(in_/size,k.xy-.5);vec3 col=mix(c_main,c_second,sat(checks*float(odd)+mixed*(r.w*.95+.06*a.x+.05*b.x)));col*=1.+tones*.62*(r.z-.5);col*=mix(vec3(1),vec3(1.10,1.,.90),tones*(k.z-.4));col*=1.+tones*(.10*b.x+.08*a.x)+matt*(.05*c.x+.05*b.y);col=over(col,col*.70,.45*(1.-soft_)*(1.-matt));
 float net=0.;if(crackle>.01){Cel z=cell(u+.0016*b.xy,ivec2(100),1.,15);net=crackle*(1.-smoothstep(.015,.07,z.edge))*(.45+.55*smoothstep(-.4,.4,a.z));col*=1.-.55*net;}
 float grime=dirt*smoothstep(-.5,.8,a.y+.35*b.z);vec3 gr=c_grout*(1.+.12*c.x+.10*b.y)*(1.-.66*grime);col=over(col,col*.62,.40*grime*(1.-soft_)+.12*grime);
 float bare=chips*smoothstep(.0016,.0002,d)*smoothstep(-.3,.2,b.z);col=over(col,c_clay*(1.+.15*c.x),bare);s.col=mix(gr,col,on);s.h=mix(.30+.07*c.x+.04*b.x,.60+.24*soft_-.34*slope+.15*w-.03*net+.035*(k.w-.5),on);float ro=mix(.10+.05*net+.12*grime+.03*b.y,.72+.06*c.y,matt);s.rough=mix(.93,ro,on);s.ao=mix(.72,1.,on);s.spec=on*mix(1.,.0,matt)+(1.-on)*.0;
}
