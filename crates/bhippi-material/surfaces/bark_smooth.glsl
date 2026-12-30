//! name: Smooth bark
//! kind: woods
//! about: Thin skin with lines of pores round the trunk, scars of old twigs, edges that roll off.
//! size: 0.7
//! deep: 0.006
//! lay: own
//! set lines 0.55 0..1 Lines of pores
//! set scars 0.5 0..1 Dark scars of twigs
//! set peel 0.45 0..1 Skin that rolls off
//! set shine 0.25 0..1 Dull or silky
//! set lichen 0.1 0..1 Green bloom
//! color main #d5cfc4 The skin
//! color dark #2a2521 Scars
//! color line #4a4039 Lines of pores
//! color under #b98f6c Under the skin
void surface(vec2 u,inout Surf s){
 float slow=fbm(bend(u,ivec2(3),3,.5,3),ivec2(4,3),6,.60,5);float ring=fbm(u,ivec2(3,34),4,.6,7);float fine=fbm(u,ivec2(40,150),3,.75,9);
 // Pores: short lines across the trunk, many sizes, in loose rows.
 float pore=0.;for(int k=0;k<3;k++){ivec2 n=k==0?ivec2(9,40):k==1?ivec2(17,86):ivec2(36,150);vec2 e=(u+vec2(0,.0035*gn(u,ivec2(6,9),11+k)))*vec2(n);ivec2 c=ivec2(floor(e));vec2 f=e-vec2(c);vec4 r=r4(wr(c,n),13+k);float has=step(r.x,lines*(k==0?.34:.55));float L=.16+.32*r.y;float d=abs(f.x-.5-(r.z-.5)*.3)/L;float w=(.10+.20*r.w)*sqrt(sat(1.-d*d));pore=max(pore,has*step(d,1.)*(1.-smoothstep(w*.5,w,abs(f.y-.5)))*(k==0?1.:k==1?.85:.6));}
 // Scars: a dark eye with brows that hang down on both sides.
 float scar=0.;float rimS=0.;{ivec2 n=ivec2(3,4);vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec4 r=r4(wr(c+g,n),21);if(r.x<scars*.62){vec2 d=(f-vec2(g)-.5-(r.yz-.5)*.6)/vec2(n)*uSize;float S=.010+.030*r.w*r.w;d.y+=.55*abs(d.x)*(1.-exp(-abs(d.x)/S));vec2 q=d/vec2(S*2.1,S*.62);float l=length(q)+.20*fbm(u,ivec2(30),4,.7,23);scar=max(scar,1.-smoothstep(.75,1.05,l));rimS=max(rimS,exp(-sq((l-1.25)/.28)));}}}}
 // Skin that tore along the trunk and rolls back.
 float tear=0.;float curl_=0.;if(peel>0.){float t=fbm(bend(u,ivec2(5),3,.6,25),ivec2(5,9),5,.62,27);float a=t-mix(1.2,.32,peel);tear=smoothstep(-.012,.012,a);curl_=exp(-sq(min(a,0.)*13.))*(1.-tear);}
 vec3 col=c_main*(1.+.10*slow+.07*ring+.05*fine);col=mix(col,c_line,sat(.85*pore));col=mix(col,c_under*(1.+.14*ring+.10*fine),tear*(1.-scar));col=mix(col,c_dark*(1.+.35*fine),scar);col*=1.-.18*rimS;
 float li=lichen*smoothstep(.0,.7,slow+.3*fbm(u,ivec2(30),4,.8,29));col=mix(col,vec3(.24,.27,.15),sat(li));s.col=col;s.h=.50+.05*slow+.05*ring+.02*fine+.10*pore-.14*tear+.30*curl_+.20*rimS-.10*scar+.10*scar*fine;
 s.rough=mix(.80,.34,shine)+.06*fine+.18*scar+.10*tear+.08*pore;s.ao=1.-.30*scar;
}
