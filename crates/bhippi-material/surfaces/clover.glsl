//! name: Clover
//! kind: ground
//! about: A carpet of clover: three leaves on every stalk, a pale mark on each, folded along the middle, dark below.
//! size: 0.45
//! deep: 0.04
//! lay: up
//! needs: stone_tools
//! set big 0.5 0..1 Small or big leaves
//! set mark 0.6 0..1 The pale mark
//! set dense 0.85 0..1 How close they stand
//! color main #3f5430 The leaves
//! color light #61773f Young leaves
//! color mark #a9b694 The pale mark
//! color ground #2c2a1c Below
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),4,.55,3);vec4 b=f4(u,ivec2(40),4,.62,23);float h=.05+.04*b.x;vec3 col=c_ground*(1.+.3*b.y);float ro=.95;int base=int(mix(13.,8.,big));
 for(int k=0;k<9;k++){float up=float(k)/9.;int n=base+(k<4?1:0);vec2 p=(u+vec2(.618,.382)*float(k)+.0012*b.xy)*float(n);ivec2 i=ivec2(floor(p));vec2 f=p-vec2(i);
  for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);uint z=hv(wr(i+g,ivec2(n)),101+k*7);vec4 r=b4(z);vec4 e=b4(hu(z+1u));if(e.w*.5+.5>dense+.25*a.y)continue;vec2 o=f-vec2(g)-.5-.42*r.xy;float R=.52*(.80+.22*r.w);o*=vec2(1.+.12*e.x,1.-.12*e.x);float w=atan(o.y,o.x)+r.z*3.1416;float l=length(o)/R;if(l>1.05)continue;
   float third=2.0943951;float c=w-third*floor(w/third)-.5*third;int leaf=int(floor(w/third));vec2 q=vec2(l*cos(c),l*sin(c));float av=abs(q.y);float edge=1.-sqrt(sq((q.x-.52)/.47)+sq(av/.365))-.24*exp(-av*11.)*smoothstep(.72,1.,q.x)+.02*b.z;if(edge<0.)continue;
   float lift=.07*av*(1.+e.y)+.045*(l-.5)*(e.z+.3)+.04*dot(o,e.xy)/R;float z_=.10+.62*up+.10*(e.z*.5+.5)*.6+lift;if(z_>h){h=z_;float t=sat(.35+.5*up+.35*e.y);vec3 q_=mix(c_main,c_light,t*.75);q_*=1.+.20*e.x+.06*b.w+.06*r.z;q_*=mix(vec3(1),vec3(1.12,1.,.82),sat(.5+.5*e.z)*.6);
    float chev=(1.-smoothstep(.02,.085,abs(q.x-.40-.55*av)))*smoothstep(.02,.10,edge);q_=mix(q_,c_mark,mark*chev*(.62+.35*e.w));float vein=1.-smoothstep(.05,.16,abs(fract((q.x-.75*av)*11.)-.5));q_*=1.+.09*vein+.20*(1.-smoothstep(.0,.025,av));q_*=mix(.45,1.06,smoothstep(.0,.9,up+.1));q_*=1.+.08*float(leaf%2);col=q_;ro=.56+.08*b.x;}}}}
 s.col=col;s.h=sat(h);s.rough=ro;s.ao=mix(.30,1.,smoothstep(.06,.60,h));s.spec=.8;
}
