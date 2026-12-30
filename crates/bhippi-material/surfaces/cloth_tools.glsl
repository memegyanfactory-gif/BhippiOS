// Yarns that go over and under each other. `n`: how many yarns each way
// (whole pairs of the pattern). `kind`: 0 linen (one over, one under), 1 twill
// (denim: the crossing moves on by one every row), 2 satin (four over, one
// under), 3 basket (two and two). Gives how high (0 to 1), which yarn is on
// top (0 lengthwise, 1 crosswise), where along it and across it.
struct Yarn{float h;float top;float along;float across;ivec2 id;float shut;};
Yarn yarn(vec2 u,ivec2 n,int kind,float round_,float slub,int s){
 vec2 w=slub*vec2(.22*gn(u,ivec2(n.x/2,3),s)+.10*gn(u,ivec2(n.x,11),s+1),.22*gn(u,ivec2(3,n.y/2),s+2)+.10*gn(u,ivec2(11,n.y),s+3));
 vec2 p=u*vec2(n)+w;ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c)-.5;ivec2 m=wr(c,n);Yarn y;
 int k=kind==0?((m.x+m.y)%2):kind==1?((m.x+m.y)%4<2?0:1):kind==2?((m.x*2+m.y)%5==0?1:0):((((m.x/2)+(m.y/2))%2));
 // Lengthwise yarns run along y, crosswise ones along x; what is on top bows up.
 float half_=mix(.36,.48,round_);float up=kind==0?1.:kind==1?.5:kind==2?.3:.5;
 float vx=1.-smoothstep(half_*.5,half_,abs(f.x))*1.;float a=sqrt(max(1.-sq(f.x/half_),0.));float b=sqrt(max(1.-sq(f.y/half_),0.));
 float bowA=k==0?1.-up*.55*sq(f.y*2.):.05+.45*sq(f.y*2.);float bowB=k==1?1.-up*.55*sq(f.x*2.):.05+.45*sq(f.x*2.);
 float ha=a>0.?.25+.45*bowA+.30*a:0.;float hb=b>0.?.25+.45*bowB+.30*b:0.;vx=0.;
 if(ha>=hb){y.h=ha;y.top=0.;y.along=p.y;y.across=f.x/half_;y.id=ivec2(m.x,0);}else{y.h=hb;y.top=1.;y.along=p.x;y.across=f.y/half_;y.id=ivec2(m.y,1);}
 y.shut=max(a,b)>0.?1.:0.;y.h=max(y.h,0.);return y;}
// The fibres of a twisted yarn: slanting lines along it.
float twist(Yarn y,float turns,int s){return .5+.5*sin(6.2831853*(y.along*turns+y.across*.55)+3.*r1(y.id,s));}
