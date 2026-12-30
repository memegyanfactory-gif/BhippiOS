//! name: Pottery
//! kind: ceramics
//! about: Fired clay, bare or under glaze: rings of the wheel, speckles of iron, glaze that thins out and pools, a net of fine cracks.
//! size: 0.4
//! deep: 0.0012
//! lay: up
//! needs: stone_tools
//! set glazed 1.0 0..1 Bare clay (0) or glazed (1)
//! set rings 0.25 0..1 Rings of the wheel
//! set speckle 0.0 0..1 Specks of iron
//! set crackle 0.0 0..1 Net of cracks in the glaze
//! set pool 0.4 0..1 Glaze thin here, thick there
//! set bloom 0.0 0..1 White bloom of lime
//! set matt 0.0 0..1 Shiny or matt glaze
//! color main #d9d7d0 The glaze or the clay
//! color second #a89b88 Where it is thin
//! color dark #4a3526 Specks, and what lies in the cracks
//! look coat=1 coat_rough=0.03 coat_bump=0.5
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(2,3),4,.42,3);vec4 b=f4(u,ivec2(18),5,.62,23);vec4 c=f4(u,ivec2(200),2,.85,41);float y=u.y+.0035*a.x;vec4 g=g4(vec2(u.x,y),ivec2(1,17),51)+.55*g4(vec2(u.x,y),ivec2(2,43),53);float fine=gn(vec2(u.x,y),ivec2(3,190),55);
 float thin=sat(.46+.24*a.x+.42*g.x*rings+.05*b.x+.05*fine);vec3 col=mix(c_main,c_second,pool*smoothstep(.45,1.,thin));col*=1.+.05*a.y+.03*b.y+(1.-glazed)*(.07*b.w+.09*c.x+.05*fine+.16*(sat(c.z-.35)-sat(-c.z-.35)));
 float dots=0.;if(speckle>.01){dots=max(smoothstep(.05,.7,spots(u+.002*b.xy,ivec2(46),.30*speckle,.10,15)),.85*smoothstep(.05,.7,spots(u+.37+.002*b.zw,ivec2(110),.32*speckle,.15,17)));col=over(col,c_dark,.78*dots*(.7+.5*b.z));}
 float net=0.;if(crackle>.01){Cel z=cell(u+.006*b.xy+.02*a.xy,ivec2(15),1.,19);Cel m=cell(u+.0025*b.zw,ivec2(46),1.,21);net=crackle*max((1.-smoothstep(.006,.022,z.edge)),.62*(1.-smoothstep(.012,.050,m.edge))*smoothstep(-.35,.35,a.z));col=over(col,c_dark,.72*net);}
 float white=bloom*smoothstep(.0,1.1,a.w+.45*b.w+.2*g.y);col=over(col,vec3(.60,.57,.52),.70*white*(.7+.3*c.y));float pit=smoothstep(.2,.9,spots(u+.13,ivec2(70),.10,.2,23));col*=1.-.25*pit*(1.-glazed);
 s.col=col;s.h=.60+rings*(.17*g.x+.030*fine)+(1.-glazed)*(.05*b.x+.045*c.x)+.020*a.x*glazed-.03*net-.14*pit*(1.-.6*glazed);s.rough=mix(.86+.05*c.y,mix(.10,.48,matt)+.04*b.x+.10*net+.05*dots,glazed);s.spec=glazed*(1.-.85*matt);
}
