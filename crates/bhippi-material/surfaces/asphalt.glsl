//! name: Asphalt
//! kind: ground
//! about: Stones held in bitumen: black when new, grey and polished where wheels run; cracks, tar, oil, puddles, a worn painted line.
//! size: 1.6
//! deep: 0.007
//! needs: stone_tools
//! set worn 0.5 0..1 New and black, or old and grey
//! set coarse 0.5 0..1 How big the stones are
//! set cracks_ 0.0 0..1 Cracks
//! set tar 0.0 0..1 Cracks filled with tar
//! set stains 0.3 0..1 Oil and dirt
//! set wet 0.0 0..1 Damp, then puddles
//! set line 0.0 0..1 A painted line, new or worn
//! color main #3d3c3b The bitumen
//! color stone #84807a The stones
//! color line #bdb9ae The paint
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.57,3);vec4 b=f4(u,ivec2(24),4,.64,23);vec4 c=f4(u,ivec2(260),2,.9,41);int n=int(mix(210.,140.,coarse));
 Cel p=cell(u+.0014*b.xy,ivec2(n),1.,5);vec4 r=r4(p.id,11);Cel q=cell(u+.0008*b.zw,ivec2(n*2+7),1.,9);vec4 k=r4(q.id,13);
 float big=step(.30,r.x)*sat(1.15-p.f1*(1.45+.9*r.y))*1.5;float small=step(.25,k.x)*sat(1.1-q.f1*(1.5+.8*k.y))*.75;float h0=min(max(big,small),.62+.25*r.z)*1.25;bool top=big>small;vec4 e=top?r:k;
 float bare=worn*smoothstep(.30,.95,h0+.14*b.x+.12*a.x);vec3 st=mix(c_stone,c_stone*(e.w<.5?vec3(1.05,.98,.90):vec3(.90,.98,1.05)),.8)*(.74+.40*e.z);vec3 bit=c_main*mix(.42,1.45,worn)*(1.+.14*c.x+.10*b.y);
 vec3 col=mix(bit,st,bare*(.30+.45*e.y));col*=1.+.10*a.y+.08*b.z;float h=.30+.40*h0*(1.-.25*worn)+.030*a.x+.03*b.x+.02*c.y;float ro=mix(.86,.74,bare)+.04*c.z;
 float dirt=stains*smoothstep(.05,1.1,a.z+.3*b.w);col*=1.-.50*dirt;ro-=.10*dirt;col=over(col,vec3(.13,.115,.092),stains*.40*smoothstep(.1,1.,a.w+.3*b.x)*(1.-h0*.7));
 if(line>.01){float x=abs(u.x-.5)*uSize-.06+.002*b.x;float on=1.-smoothstep(-.001,.002,x);on*=smoothstep(.0,.25,line*1.9-.55*h0-.75*sat(.5+.6*a.y+.35*b.w));col=mix(col,c_line*(1.+.06*b.x+.05*c.w)*(1.-.25*dirt),on);h+=.05*on;ro=mix(ro,.62,on);}
 // Long cracks, open or filled with tar, and nets of small ones.
 if(cracks_>.01||tar>.01){bool full=tar>.01;float w=rift(u+(full?.61:0.),ivec2(2,3),full?.020:.013,.25+.5*max(cracks_,tar),71);if(full){w=smoothstep(.30,.55,w);col=over(col,c_main*.20,w);h=mix(h,.62+.05*b.x,w*.85);ro=mix(ro,.42+.06*c.x,w);w=0.;}
  if(cracks_>.01)w=max(w,.8*rift(u+.37,ivec2(13),.060,.65*cracks_-.12+.4*cracks_*a.x,73));col=over(col,c_main*.16,w);h-=.34*w;ro=mix(ro,.95,w);col=over(col,col*1.25,.35*(1.-w)*smoothstep(.0,.3,w));}
 if(wet>.01){float lie=.44+.24*a.x+.12*a.w;float level=mix(.35,1.02,wet);float w=smoothstep(.08,-.02,h+.9*(lie-.44)+.45-level);float film=wet*(.7+.3*smoothstep(-.4,.4,a.w));col*=mix(1.,.46,film);ro=mix(ro,mix(.30,.20,h0),film);h=mix(h,max(h,level-.45-.9*(lie-.44)),w);ro=mix(ro,.035,w);col*=mix(1.,.75,w);}
 s.col=col;s.h=h;s.rough=ro;s.spec=1.;
}
