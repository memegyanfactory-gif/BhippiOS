//! name: Printed page
//! kind: paper
//! about: Columns of small print, headlines and grey pictures on cheap paper; no letter is a real one.
//! size: 0.32
//! deep: 0.00012
//! needs cloth_tools
//! set columns_ 4 1..8 Columns across a tile
//! set lines_ 104 40..200 Lines in a tile
//! set pictures 0.3 0..1 How many pictures
//! set heads 0.5 0..1 How many headlines
//! set yellowed 0.4 0..1 Gone yellow with age
//! set through 0.35 0..1 The back shines through
//! color main #d9d4c6 The paper
//! color ink #262524 The ink
//! color old_ #b9a072 Yellowed
// Signs that look like letters and are none: strokes put together by chance.
float sign_(vec2 f,ivec2 id,int s){vec4 r=r4(id,s);vec4 e=r4(id,s+1);if(f.x<0.||f.x>1.||f.y<-.35||f.y>1.45)return 0.;float w=.13;float o=9.;bool tall=r.w>.78;bool tail=r.w<.12;float top=tall?1.42:.98;float foot=tail?-.33:0.;
 if(r.x<.62)o=min(o,max(abs(f.x-.17)-w,max(foot-f.y,f.y-top)));if(r.y<.55)o=min(o,max(abs(f.x-.80)-w,max(-f.y,f.y-.98)));if(r.z<.5||r.x>.62){float d=abs(length((f-vec2(.49,.49))*vec2(1.12,1.))-.41)-w*.82;if(r.z<.25)d=max(d,.35-f.x*.6-f.y*.3);o=min(o,d);}
 if(e.x<.45)o=min(o,max(abs(f.y-.50)-w*.62,abs(f.x-.48)-.33));if(e.y<.35)o=min(o,max(abs(f.y-.93)-w*.7,abs(f.x-.45)-.33));if(e.z<.22)o=min(o,max(abs(f.y-.05)-w*.7,abs(f.x-.5)-.36));return 1.-smoothstep(-.05,.06,o);}
// A line of words: `x` in letters from the start of the line, `many` fit in it.
float words_(float x,float y,int line,float many,float last,int s){if(x<0.||x>many*last||y<-.35||y>1.45)return 0.;int c=int(floor(x));float gap=0.;int k=(c+int(r1(ivec2(line,1),s)*40.))/1;float a=r1(ivec2(k/7,line),s+3);int cut_=int(a*6.);if(k%7==cut_||(a>.72&&k%7==(cut_+3)%7))return 0.;return sign_(vec2((fract(x)-.05)/.88,y),ivec2(c,line),s+7);}
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),4+Z0,.55,3);float cloud=fbm(u,ivec2(60),4+Z0,.75,5);float fine=fbm(u,ivec2(420),2+Z0,.85,7);int nc=int(columns_+.5);int nl=int(lines_)/8*8;float cx=u.x*float(nc);int col_=int(floor(cx));float fx=(fract(cx)-.045)/.91;float ly=(1.-u.y)*float(nl);
 // Each column is cut into blocks of eight lines: print, a headline, a picture.
 int blk=int(floor(ly/8.));blk=((blk%(nl/8))+nl/8)%(nl/8);float iny=ly-8.*floor(ly/8.);vec4 b=r4(ivec2(col_,blk/2),11);bool first=blk%2==0;float ink=0.;float many=30.*float(4)/float(nc)*float(nl)/104.*.92;
 if(fx>0.&&fx<1.){
  if(first&&b.x<heads*.6){float big=iny/3.6;int row=int(floor(big));float y=1.-(fract(big)-.12)/.70;if(row<2)ink=words_(fx*many*.30,y*1.15-.1,row+blk*2+col_*97,many*.30,row==1?.62:1.,31);else{float l=floor(iny);ink=l>=7.?words_(fx*many,(1.-fract(iny))*1.35-.30,int(l)+blk*8+col_*977,many,1.,41):0.;}}
  else if(b.y<pictures*.7){// a picture in dots
   vec2 q=vec2(fx,(iny+(first?0.:8.))/16.);if(q.y>.03&&q.y<.93){float v=.5+.55*fbm(vec2(u.x,u.y),ivec2(nc*3,nl/10),4+Z0,.55,13+col_);v=sat(v*1.1-.25*(q.y-.4));vec2 g=vec2(u.x+u.y,u.x-u.y)*float(nl)*2.1;vec2 f=fract(g)-.5;ink=smoothstep(-.09,.09,sqrt(v)*.72-length(f));if(min(min(fx,1.-fx),min(q.y-.03,.93-q.y)*1.2)<.008)ink=1.;}}
  else{float l=floor(iny);int line=int(l)+blk*8+col_*977;ink=words_(fx*many,(1.-fract(iny))*1.35-.30,line,many,r1(ivec2(line,5),17)<.09?.55:1.,41);if(first&&l<1.&&b.z<.3)ink=0.;}}
 if(abs(fract(cx+.5)-.5)<.0035*float(nc)*.5&&b.w<.8)ink=max(ink,.7);
 // Ink is grey where the plate hardly touched, and it bleeds a little.
 ink*=sat(.80+.22*slow+.30*cloud*.6+.2*fine);float back=through*.16*sat(.5+1.4*fbm(u,ivec2(nc*9,nl),2+Z0,.6,19))*step(.02,fract(cx))*(.6+.4*step(.4,r1(ivec2(col_+3,blk/2),21)));
 vec3 c=c_main*(1.+.035*cloud+.03*fine);c=mix(c,c_old_*(1.+.05*cloud),yellowed*sat(.45+.6*slow));c*=1.-back;c=mix(c,c_ink,ink*.88);s.col=c;s.h=.5+.18*cloud+.14*fine-.05*ink;s.rough=.88-.10*ink;s.spec=.7;
}
