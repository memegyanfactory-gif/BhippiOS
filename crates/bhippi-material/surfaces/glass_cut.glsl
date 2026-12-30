//! name: Glass with a pattern
//! kind: glass
//! about: Pressed and broken glass: ribs, the hammered skin of a bathroom window, cracks from one blow.
//! size: 0.20
//! deep: 0.0030
//! set flutes 0.0 0..1 Upright ribs
//! set hammer 0.0 0..1 Hammered skin
//! set cracks_ 0.0 0..1 Cracks from one point
//! set count 0.45 0..1 How fine
//! color main #e3f0ea Its colour: what is left of white light after its own depth
//! look coat=0 ior=1.52 glass=1 glass_depth=0.25
//! lay: up
void surface(vec2 u,inout Surf s){
 float h=.5;float rough_=.03;float white_=0.;
 if(flutes>0.){float n=floor(mix(6.,28.,count)+.5);float x=fract(u.x*n)*2.-1.;h=mix(h,sqrt(max(1.-x*x*.92,0.))*.9,flutes);}
 if(hammer>0.){int n=int(mix(9.,40.,count));float d=dents(bend(u,ivec2(n),2,.25,3),ivec2(n),.9,5.5,5);h=mix(h,sat(.85-1.15*d),hammer);}
 if(cracks_>0.){vec2 p=fract(u-vec2(.47,.55)+.5)-.5;float r=max(length(p),1e-4);float a=atan(p.y,p.x)/6.2831853+.5;float t=0.;float tilt=0.;
  // Long cracks run away from the blow, nearly straight; between two of them short ones go across.
  for(int k=0;k<2;k++){int n=k==0?13:19;float x=a*float(n);int i=int(floor(x));float wl=k==0?.0013:.0009;
   for(int j=-1;j<=1;j++){ivec2 id=ivec2(((i+j)%n+n)%n,k);vec4 q=r4(id,43);vec4 e=r4(ivec2((id.x+1)%n,k),43);float bend_=.05*sin(r*9.+q.w*6.)+.02*sin(r*29.+q.z*6.);float w0=(float(i+j)+.5+(q.x-.5)*.75+bend_)/float(n);float d=abs(a-w0)*6.2831853*r;float from=k==0?0.:.04+.22*q.y;float to=k==0?.50+.3*q.z:from+.10+.2*q.z;
    t=max(t,(1.-smoothstep(wl*.4,wl*1.2,d))*step(from,r)*(1.-smoothstep(to-.012,to,r)));
    if(k==0){float w1=(float(i+j)+1.5+(e.x-.5)*.75)/float(n);float mid=(w0+w1)*.5;float half_=(w1-w0)*3.1415927;float o=(a-mid)*6.2831853;if(abs(o)<half_){float along_=r*cos(o);for(int m=0;m<3;m++){vec4 z=r4(ivec2(id.x,m),47);float at=(.03+.07*float(m)+.05*z.x)*cos(half_)+(z.y-.5)*.25*r*sin(o);t=max(t,(1.-smoothstep(.0004,.0012,abs(along_-at)))*step(.35,z.z));}
     tilt=dot(p,vec2(q.y-.5,q.z-.5));}}}}
  h+=tilt*2.6*(1.-smoothstep(.2,.45,r))*cracks_;float crush=(1.-smoothstep(.006,.030,r))*fb(u,ivec2(120),3,.75,51);float hole=1.-smoothstep(.003,.008,r+.002*gn(u,ivec2(60),53));t=max(t,max(crush,hole));h-=.30*t*cracks_;rough_=mix(rough_,.45,sat(t*1.2)*cracks_);white_=t*cracks_;}
 s.col=mix(c_main,vec3(.93),white_*.5);s.h=h;s.rough=rough_;s.ao=1.;
}
