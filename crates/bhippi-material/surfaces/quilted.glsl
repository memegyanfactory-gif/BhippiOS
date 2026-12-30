//! name: Quilted cloth
//! kind: cloth
//! about: Two cloths with wadding between, sewn together in diamonds or in rows.
//! size: 0.24
//! deep: 0.010
//! lay: own
//! needs cloth_tools
//! set diamonds 3 0..8 Diamonds in a tile (0: rows instead)
//! set rows 4 1..10 Rows in a tile, when there are no diamonds
//! set threads_ 460 100..800 Threads in a tile
//! set gathers 0.6 0..1 Small folds along the seams
//! set shine 0.1 0..1 Cotton to nylon
//! set tones 0.3 0..1 Threads that differ
//! color main #56665c The cloth
//! color thread #8d968c The seams
//! look sheen=0.12
void surface(vec2 u,inout Surf s){
 ivec2 n=ivec2(int(threads_)/2*2);Thread t=threads(u,n,0,vec2(1.),.3,3);float fib=fibre_(t,n,.5,11);float slow=fbm(u,ivec2(3),4+Z0,.55,21);float puff;float st;float in_;float fold=0.;
 if(diamonds>.5){int d=int(diamonds+.5);vec3 k=quilt_(u,d,uSize,.0034,.00034);puff=k.x;st=k.y;in_=k.z;vec2 w=vec2(u.x+u.y,u.x-u.y)*float(d);vec2 f=.5-abs(fract(w)-.5);float a=gn(vec2(w.y,w.x*.3)/float(d)*.5,ivec2(d*22,d),23);float b=gn(vec2(w.x,w.y*.3)/float(d)*.5,ivec2(d*22,d),25);fold=a*exp(-sq(f.x/.17))+b*exp(-sq(f.y/.17));}
 else{int r=int(rows+.5);float y=u.y*float(r)+.03*gn(u,ivec2(6,r),27);float f=abs(fract(y)-.5);float m=uSize/float(r);puff=pow(sat(1.-pow(f*2.,2.5)),.6);vec2 k=seam_(u.x*uSize,(.5-f)*m*sign(fract(y)-.5),uSize/floor(uSize/.0034),.00034);st=k.x;in_=k.y;fold=gn(vec2(u.x,u.y),ivec2(46,r),29)*exp(-sq((.5-f)/.22))*1.2+.8*gn(bend(u,ivec2(9,r),2+Z0,.4,31),ivec2(13,r*2),33)*puff;}
 float h=.12+.72*puff*(.94+.10*slow)+gathers*.055*fold*(1.-.6*in_)-.05*in_+.012*(t.h-.5);vec3 c=c_main*(1.+tones*(.22*(r1(t.id,13)-.5)+.18*fib)+.05*slow)*mix(.72,1.03,smoothstep(.3,.86,t.h));c*=1.-.28*in_;float ro=mix(.88,.34,shine)+.05*slow;
 if(st>0.){c=c_thread*(.62+.45*st);h=max(h,.125+.035*st);ro=.6;}
 s.col=c;s.h=sat(h);s.rough=ro;s.spec=mix(.7,1.,shine);
}
