//! name: Herringbone parquet
//! kind: woods
//! about: Blocks of hardwood laid in a herringbone, sanded flat.
//! size: 0.8
//! deep: 0.0012
//! lay: up
//! needs wood_tools
//! set uneven 0.5 0..1 How different the blocks are
//! set contrast 0.5 0..1 Dark rings against pale wood
//! set gap 0.25 0..1 How wide the joints are
//! set worn 0.2 0..1 Scratches of many feet
//! color light #b98a55 Pale wood
//! color dark #744621 Dark rings
//! color knot #2f1b10 Pores and joints
void surface(vec2 u,inout Surf s){
 // Blocks four times as long as wide; the pattern comes back every eight widths.
 vec2 p=u*16.;ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);int k=(((c.x-c.y)%8)+8)%8;bool flat_=k<4;vec2 l;ivec2 id;
 if(flat_){l=vec2((float(k)+f.x)/4.,f.y);id=ivec2(c.x-k,c.y);}else{int m=k-4;l=vec2((float(3-m)+f.y)/4.,1.-f.x);l.x=(float(3-m)+f.y)/4.;id=ivec2(c.x,c.y-(3-m))+ivec2(900,0);}
 ivec2 ii=flat_?wr(id,ivec2(16)):wr(id-ivec2(900,0),ivec2(16))+ivec2(40,0);vec4 t=r4(ii,5);
 float w0=uSize/16.;vec2 e=vec2(min(l.x,1.-l.x)*4.*w0,min(l.y,1.-l.y)*w0);float g=mix(.00015,.0011,gap);float rim=min(e.x,e.y)-g;float in_=smoothstep(-.0002,.0007,rim);
 vec2 q=vec2(l.x*.25+t.x,l.y*.0625+t.y);Wood w=wood(q,int(mix(120.,240.,t.z)),mix(.3,.9,t.w),.0,.6,1.,21);
 float tone=(t.z-.5)*uneven;vec3 col=mix(c_light,c_dark,sat(.20+contrast*(w.ring-.12)+.55*tone+.20*w.tone+.08*w.fibre));col*=1.+.09*w.fibre+.28*tone;col=mix(col,c_knot,.55*w.pore);
 float hair=worn*max(scratch(u,ivec2(9),.95,.006,.6,6.,31),.7*scratch(u+.3,ivec2(18),.9,.010,.3,6.,33));
 s.col=mix(c_knot*.35,col,in_)*(1.+.25*hair);s.h=mix(.1,.74+.05*(t.w-.5)-.10*w.pore+.02*w.fibre-.06*hair,in_);s.rough=mix(.9,.46+.04*w.fibre+.12*w.pore+.10*hair,in_);s.ao=mix(.45,1.,in_);
}
