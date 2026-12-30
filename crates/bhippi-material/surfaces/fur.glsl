//! name: Fur and hide
//! kind: fur
//! about: Hairs in locks that lie over each other: short cow hide, long fur, sheepskin.
//! size: 0.3
//! deep: 0.0016
//! lay: own
//! needs cloth_tools
//! set count 22 5..60 Locks across a tile
//! set long_ 0.62 0.2..0.65 Short or long to its room
//! set wide 0.20 0.06..0.5 Thin or broad locks
//! set hair_ 9 3..30 Hairs across a lock
//! set wild 0.5 0..3.2 Combed or every way
//! set curl 0.2 0..1.6 Straight or curled
//! set patches 0.0 0..1 Patches of the second colour
//! set patch_size 3 1..8 How many patches in a tile
//! set spots_ 0.0 0..1 Small spots of the second colour
//! set stray 0.6 0..1 Single hairs that lie across
//! set shine 0.35 0..1 Dull or silky
//! color main #6b4a30 The hairs
//! color tip #a07a52 Their tips
//! color root #2b1c12 At the skin
//! color second #e4dccd Second colour
//! look sheen=0.35
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),4+Z0,.55,3);vec2 lie=vec2(gn(u,ivec2(3),5),gn(u,ivec2(3),7));float way0=-1.571+wild*.9*lie.x;float h=.17;vec3 col=mix(c_root,c_main,.30)*(.82+.4*vn(u,ivec2(400,120),9));float ro=.8;
 float ptc=patches>.01||spots_>.01?fbm(bend(u,ivec2(int(patch_size)*2),3+Z0,.5,13),ivec2(int(patch_size)),4+Z0,.5,15):0.;
 for(int k=0;k<13+Z0;k++){int nn=int(count)+(k%4)*2;ivec2 n=ivec2(nn);vec2 p=(u+vec2(.37,.19)*float(k))*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);
  for(int i=0;i<9+Z0;i++){ivec2 g=ivec2(i%3-1,i/3-1);ivec2 w=wr(c+g,n);vec4 r=r4(w,21+k*9);vec4 e=r4(w,22+k*9);float a=way0+(r.z-.5)*(.30+wild);vec2 d=vec2(cos(a),sin(a));vec2 q=f-vec2(g)-.5-(r.xy-.5)*.8;
   float t=dot(q,d)/long_;if(abs(t)>=1.)continue;t=t*.5+.5;float v=dot(q,vec2(-d.y,d.x))-curl*wide*(e.x-.5)*3.*sin(t*(3.+6.*curl)+e.z*6.)*t;float ww=wide*(.5+.9*e.y*e.y)*pow(1.-t*.97,.70)*smoothstep(-.25,.18,t);float x=v/max(ww,1e-4);if(abs(x)>=1.)continue;
   // Every hair of a lock ends at another place; together they run to its tip.
   float y=(x*.5+.5)*hair_+.35*sin(t*5.+r.w*40.);ivec2 who=ivec2(int(y)+w.x*41,w.y*7+k);vec4 hr=r4(who,31);if(t>.70+.30*hr.x-.22*x*x)continue;float hf=fract(y)*2.-1.;float rd=sqrt(max(1.-hf*hf,0.));
   float z=.08+.42*(float(k)*.8+e.w*3.+hr.y*1.5)/14.+.34*t*(1.-.40*t)+.06*(1.-x*x)+.016*rd;if(z>h){h=z;float pt=step(.01,patches)*smoothstep(-.03,.03,ptc-mix(.75,-.55,patches)+.10*(hr.z-.5));float spt=step(.01,spots_)*smoothstep(.0,.08,ptc-.35+.5*(e.z-.5)-.6*(1.-spots_));pt=max(pt,spt);
     vec3 m=mix(c_main,c_second,pt);vec3 tp=mix(c_tip,c_second*1.10,pt);vec3 rt=mix(c_root,c_second*.42,pt);
     col=mix(rt,m,smoothstep(.0,.42,t+.25*(e.w-.5)));col=mix(col,tp,smoothstep(.5,1.,t)*(.35+.6*hr.w));col*=(.70+.52*hr.z)*(.74+.28*rd);col*=.92+.16*e.z;col*=mix(.80,1.05,smoothstep(.15,.70,z));ro=mix(.72,.40,shine)+.14*(1.-hr.w);}}}
 // Single hairs lie across the locks, each its own way.
 if(stray>.01)for(int k=0;k<8+Z0;k++){if(float(k)>=1.+7.*stray)break;vec4 w=curl_(u+vec2(.23,.41)*float(k),ivec2(int(count*1.5)+k*2),1.02,.38/hair_*wide*2.,way0,.8+wild*1.3,.22+curl,.9,301+k*7);if(w.x>0.){float t=w.y*.5+.5;float z=.12+.62*w.x+.10*(w.w-.5);if(z>h-.10){float pt=step(.01,patches)*smoothstep(-.03,.03,ptc-mix(.75,-.55,patches)+.06*(w.w-.5));vec3 m=mix(mix(c_main,c_tip,.25+.75*w.w),c_second*(.9+.2*w.w),pt);col=mix(col,m*(.80+.35*w.w),.80*sqrt(1.-w.z*w.z)*(1.-.5*abs(w.y)));h=max(h,z*.96);}}}
 s.col=col*(1.+.09*slow);s.h=sat(h);s.rough=ro;s.ao=mix(.76,1.,smoothstep(.15,.55,h));s.spec=.8;
}
