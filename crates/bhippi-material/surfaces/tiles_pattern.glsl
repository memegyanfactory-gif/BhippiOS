//! name: Patterned tiles
//! kind: ceramics
//! about: Cement tiles with a pattern of their own pressed into them in four colours: matt, worn by feet, a little stained.
//! size: 0.8
//! deep: 0.0014
//! lay: up
//! needs: stone_tools
//! set design 0.0 0..1 Star and petals (0), arcs (0.5), woven bands (1)
//! set worn 0.45 0..1 Worn by feet
//! set joint 0.3 0..1 How wide the joints are
//! set tones 0.4 0..1 How different the tiles are
//! set glazed 0.0 0..1 Matt cement or painted under glaze
//! color main #c4bcaa The ground
//! color second #46545c The first colour
//! color third #8a5b48 The second colour
//! color fourth #8d8a78 The third colour
//! color grout #7f786c Grout
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.58,3);vec4 b=f4(u,ivec2(28),4,.64,23);vec4 c=f4(u,ivec2(230),2,.85,41);ivec2 n=ivec2(4);vec2 q=u*4.;vec2 i=floor(q);ivec2 id=wr(ivec2(i),n);vec4 r=r4(id,3);vec4 k=r4(id,5);vec2 f=(q-i)*2.-1.;float w=uSize/4.;
 vec2 p=f+.006*b.xy+.004*c.xy+(r.xy-.5)*.012;vec2 m=abs(p);float e=.010;vec3 col=c_main;
 #define LAYIN(D,C) col=mix(col,C,smoothstep(e,-e,D))
 if(design<.25){float corner=length(m-1.);LAYIN(corner-.60,c_second);LAYIN(corner-.51,c_main);LAYIN(corner-.42,c_fourth);LAYIN(corner-.20,c_third);
  float lens=max(length(m-vec2(.0,.66)),length(m-vec2(.66,.0)))-.66;LAYIN(lens,c_second);LAYIN(lens+.055,c_third);float axis=max(length(vec2(min(m.x,m.y)-.40,max(m.x,m.y)-.52)),length(vec2(min(m.x,m.y)+.40,max(m.x,m.y)-.52)))-.47;LAYIN(axis,c_fourth);LAYIN(axis+.05,c_main);
  float star=min(max(m.x,m.y)-.17,(m.x+m.y)*.7071-.17);LAYIN(star,c_main);LAYIN(star+.045,c_second);LAYIN(length(p)-.065,c_main);}
 else if(design<.75){vec2 o=p;if(r.z>.5)o.x=-o.x;float A=length(o-vec2(-1.,-1.));float B=length(o-vec2(1.,1.));float D=min(A,B);LAYIN(abs(D-1.)-.34,c_second);LAYIN(abs(D-1.)-.22,c_main);LAYIN(abs(D-1.)-.12,c_third);LAYIN(abs(D-.42)-.035,c_fourth);LAYIN(abs(length(vec2(o.x-1.,o.y+1.))-.42)-.035,c_fourth);LAYIN(abs(length(vec2(o.x+1.,o.y-1.))-.42)-.035,c_fourth);LAYIN(length(m-1.)-.14,c_second);}
 else{vec2 o=m;float band=abs(o.x-.5)-.20;float band2=abs(o.y-.5)-.20;bool up=(int(step(0.,p.x*p.y))+int(step(.5,.5)))%2==1;vec3 A=c_second;vec3 B=c_third;if(up){LAYIN(band-.05,c_main);LAYIN(band,A);LAYIN(band+.13,c_fourth);LAYIN(band2-.05,c_main);LAYIN(band2,B);LAYIN(band2+.13,c_fourth);}else{LAYIN(band2-.05,c_main);LAYIN(band2,B);LAYIN(band2+.13,c_fourth);LAYIN(band-.05,c_main);LAYIN(band,A);LAYIN(band+.13,c_fourth);}LAYIN(max(m.x,m.y)-.15,c_second);LAYIN(max(m.x,m.y)-.08,c_main);}
 col*=1.+tones*.30*(r.w-.5)+.06*b.x+.09*c.x+.05*a.x;col*=1.+.16*(sat(c.z-.4)-sat(-c.z-.4));float wear=worn*smoothstep(.0,1.1,a.y+.35*b.y+.3*(k.x-.5));col=mix(col,mix(vec3(lum(col)),col,.55)*.85+.07,.55*wear);col*=1.-.40*worn*smoothstep(.1,1.2,a.z+.4*b.z);
 vec2 o=abs(f)*w*.5-.5*w+mix(.0006,.0022,joint)+.001;float d=.001-length(max(o,0.))-min(max(o.x,o.y),0.)-worn*.0022*smoothstep(.5,1.2,b.w+.3*c.y);float on=smoothstep(-.0002,.0007,d);
 s.col=mix(c_grout*(1.+.15*c.x)*(1.-.35*sat(a.w+.3)),col,on);s.h=mix(.42+.06*c.x,.70+.10*(k.y-.5)+dot(f,k.zw-.5)*.10+.03*b.w+.03*c.y*(1.-glazed)-.10*(1.-sat(d/.0025)),on);s.rough=mix(.92,mix(.62+.10*b.x-.16*wear,.13+.06*b.x,glazed),on);s.ao=mix(.75,1.,on);
}
