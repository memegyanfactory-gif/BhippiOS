//! name: Moss
//! kind: ground
//! about: Cushions of moss: thousands of tiny rosettes, bright at the tips, dark between the cushions, brown where it is dry. Alone, or as a layer.
//! size: 0.4
//! deep: 0.024
//! needs: stone_tools
//! set cushions 0.6 0..1 A flat carpet or round cushions
//! set dry 0.25 0..1 Brown, dry places
//! set stars 0.6 0..1 How far the single tips stand out
//! color root #1f2115 Between the cushions
//! color main #474a2a The moss
//! color tip #8a8752 Its tips
//! color dry #6a5a3e Dry places
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.56,3);vec4 b=f4(u,ivec2(34),4,.70,23);vec4 c=f4(u,ivec2(200),2,.95,41);
 Cel p=cell(u+.030*a.xy+.0035*b.xy,ivec2(7),.95,11);vec4 r=r4(p.id,12);Cel q=cell(u+.31+.010*a.zw+.0022*b.zw,ivec2(19),1.,13);vec4 k=r4(q.id,14);
 float big=pow(sat(1.-sq(p.f1*(1.02+.22*r.y))),.6)*(.60+.40*r.x);float mid=pow(sat(1.-sq(q.f1*1.10)),.6)*(.55+.45*k.x);float body=mix(.55+.08*a.z,.70*big+.30*mid,cushions);
 // Two sheets of rosettes; the higher tip is the one that is seen.
 float t=0.;vec4 own=vec4(0);for(int i=0;i<2;i++){ivec2 n=ivec2(i==0?84:132);Cel e=cell(u+vec2(.17,.29)*float(i)+.0010*b.xy+.0004*c.xy,n,1.,15+i);vec4 m=r4(e.id,17+i);float w=atan(e.to.y,e.to.x)+m.x*6.28;float x=e.f1*(1.28-.62*(.5+.5*cos(w*(m.y<.5?5.:6.))));float z=sat(1.-x)*(.35+.65*m.z)*(i==0?1.:.86);if(z>t){t=z;own=m;}}
 float tip=sat(t*1.35+.22*c.z);float h=.06+.66*body+.045*b.x+stars*.17*tip+.012*c.w;float lit=.42*body+.74*tip-.10+.10*b.y;
 vec3 col=mix(c_root,c_main,smoothstep(.04,.52,lit));col=mix(col,c_tip,smoothstep(.46,1.02,lit)*(.60+.40*own.w));col*=1.+.30*(own.w-.5)+.16*(r.z-.5)+.12*a.w+.10*c.x;col*=mix(vec3(1),vec3(1.12,1.,.80),sat(.5*k.z+.4*a.y));
 col=over(col,c_dry*(.60+.5*own.z)*(.45+.95*lit),dry*1.3*smoothstep(.0,.8,a.y+.35*b.w+.30*(k.w-.5)));
 s.col=col;s.h=h;s.rough=.94;s.ao=mix(.42,1.,smoothstep(.05,.50,body))*mix(.55,1.,smoothstep(.0,.40,tip));s.alpha=smoothstep(.0,.10,body-.12+.10*tip);s.spec=.5;
}
