//! name: Frost
//! kind: wear
//! about: Ice that grew in feathers over something cold: long stems, side needles of every length, a thin breath of white between them.
//! size: 0.35
//! deep: 0.0004
//! needs: stone_tools
//! set much 0.7 0..1 How far it has grown
//! set fine_ 0.5 0..1 Coarse or fine feathers
//! color main #e2e9ed The frost
//! color thin #a9bac6 Where it is thin
//! look scatter=0.4 scatter_color=#b8d4ec
float feather(vec2 u,ivec2 n,float dense,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);float t=0.;
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);ivec2 id=wr(c+g,n);vec4 r=r4(id,s);vec2 o=rot(r.z*6.2831)*(f-vec2(g)-.5-(r.xy-.5)*.5);float l=.60+.38*r.w;float a=o.x/l+.5;if(a<0.||a>1.)continue;o.y+=(r.y-.5)*.9*o.x*o.x;float v=abs(o.y);int side=o.y>0.?1:0;
  float q=(o.x-v*.70)*dense;int i=int(floor(q));float e=r1(ivec2(i*2+side,id.x*37+id.y),s+5);float len=(.05+.24*(1.-a))*smoothstep(0.,.10,a)*(.35+.65*e);float k=v/len;float line=0.;if(k<1.){float th=.10+.26*(1.-k);line=(1.-smoothstep(th*.4,th,abs(fract(q)-.5)))*(1.-.55*k);float q2=(o.x+v*.35)*dense*2.6;line=max(line,.45*(1.-k)*(1.-smoothstep(.08,.26,abs(fract(q2)-.5))));}
  float stem=1.-smoothstep(.0,.010+.012*(1.-a),v);t=max(t,max(stem,line)*(1.-.35*a)*(.55+.45*r.x));}}
 return t;}
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.56,3);vec4 b=f4(u,ivec2(24),4,.64,23);vec4 c=f4(u,ivec2(260),2,.9,41);vec2 q=u+.012*a.xy+.0008*b.xy;int n=int(mix(2.,5.,fine_));float t=max(max(feather(q,ivec2(n),34.,11),.95*feather(q+.37,ivec2(n+1),32.,13)),max(.88*feather(q+.71,ivec2(n*2+1),24.,15),.70*feather(q+.19,ivec2(n*4+1),16.,17)));
 float all_=smoothstep(-.95,.35,a.z+.3*b.z+much*1.6-.8);float grain=smoothstep(-.2,1.,c.x+.5*b.x);float film=(.10+.28*grain)*all_;float k=sat(t*(.25+.85*all_)*(.85+.25*c.y)+film*(1.-t));s.col=mix(c_thin,c_main,smoothstep(.1,.8,k))*(1.+.04*c.y);s.h=.15+.75*k+.05*c.x;s.rough=.50+.15*b.y;s.alpha=sat(k*1.2)*smoothstep(.0,.12,much);s.spec=1.;
}
