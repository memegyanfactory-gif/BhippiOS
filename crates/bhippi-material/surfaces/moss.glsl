//! name: Moss
//! kind: ground
//! about: Cushions of moss: thousands of tiny stars, bright at the tips, dark between the cushions, brown where it is dry. Alone, or as a layer.
//! size: 0.4
//! deep: 0.016
//! needs: stone_tools
//! set cushions 0.6 0..1 A flat carpet or round cushions
//! set dry 0.25 0..1 Brown, dry places
//! set stars 0.6 0..1 How far the single tips stand out
//! color root #23270f Between the cushions
//! color main #4a5321 The moss
//! color tip #878a45 Its tips
//! color dry #6b5936 Dry places
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.58,3);vec4 b=f4(u,ivec2(30),4,.66,23);
 Cel c=cell(u+.045*a.xy+.004*b.xy,ivec2(8),.95,11);vec4 r=r4(c.id,12);Cel d=cell(u+.010*a.zw+.003*b.zw,ivec2(23),1.,13);vec4 k=r4(d.id,14);
 float big=sqrt(sat(1.-sq(c.f1*1.12)))*(.55+.45*r.x);float mid=sqrt(sat(1.-sq(d.f1*1.18)))*(.5+.5*k.x);
 Cel t=cell(u+.0022*b.xy,ivec2(112),1.,15);vec4 e=r4(t.id,16);float w=atan(t.to.y,t.to.x)+e.x*6.28;float star=sat(1.-t.f1*(1.45-.28*cos(w*6.)))*(.45+.55*e.y);
 float body=mix(.5+.10*a.z,.72*big+.28*mid,cushions);float h=.12+.62*body+.05*b.x+.22*stars*star;float lit=sat(.75*body+.55*star-.12+.12*b.y);
 vec3 col=mix(c_root,c_main,smoothstep(.05,.62,lit));col=mix(col,c_tip,smoothstep(.55,1.15,lit)*(.55+.4*e.z));col*=1.+.22*(e.w-.5)+.14*(r.y-.5)+.12*a.w;col*=mix(vec3(1),vec3(1.16,1.,.80),sat(.5*k.z+.4*a.y));
 col=over(col,c_dry*(.75+.5*e.z)*(.6+.7*lit),dry*1.3*smoothstep(.0,.8,a.y+.35*b.w+.25*(k.w-.5)));
 s.col=col;s.h=h;s.rough=.93;s.ao=mix(.55,1.,smoothstep(.10,.55,h));s.alpha=smoothstep(.0,.10,body-.12+.10*star);s.spec=.55;
}
