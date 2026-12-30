// Ornaments drawn by sums: leaves, fans of petals and what is made of them.
// All give how far one is inside (positive) in cells of the pattern.

// One leaf from `c` in direction `a`, bent by `bow`.
float leaf_(vec2 p,vec2 c,float a,float l,float w,float bow){vec2 d=vec2(cos(a),sin(a));vec2 q=p-c;float x=dot(q,d)/l;float y=dot(q,vec2(-d.y,d.x))-bow*l*x*x;if(x<=0.||x>=1.)return -1.;return w*pow(sin(3.14159*pow(x,.78)),.85)-abs(y);}
// A fan of `n` such leaves, `step_` apart, the first one at `a`.
float fan_(vec2 p,vec2 c,float a,float step_,int n,float l,float w,float less){vec2 q=p-c;float t=atan(q.y,q.x)-a;t=t-6.2831853*floor((t+3.14159)/6.2831853);float k=clamp(floor(t/step_+.5),0.,float(n-1));float m=l*(1.-less*abs(k-.5*float(n-1))/max(.5*float(n-1),.5));return leaf_(p,c,a+k*step_,m,w,0.);}
// One flower of damask, the same left and right; it stands in -.5 to .5.
// x: the solid parts, y: the lines cut into them, z: the frame round it.
vec3 damask_(vec2 p){p.x=abs(p.x);float h=1.5707963;float f=-1.;
 f=max(f,fan_(p,vec2(0,.13),h-.42*3.,.42,7,.215,.034,.30));f=max(f,.052-length((p-vec2(0,.13))*vec2(1.,.86)));
 f=max(f,leaf_(p,vec2(.012,.04),.62,.28,.044,.55));f=max(f,leaf_(p,vec2(.012,-.05),.10,.31,.056,.75));f=max(f,leaf_(p,vec2(.012,-.12),-.42,.26,.048,.55));f=max(f,leaf_(p,vec2(.13,.005),1.30,.17,.026,-.45));f=max(f,leaf_(p,vec2(.012,.085),1.02,.20,.026,.5));f=max(f,leaf_(p,vec2(.012,-.165),-.85,.15,.026,.4));f=max(f,leaf_(p,vec2(.17,-.05),-.55,.11,.020,.5));
 f=max(f,fan_(p,vec2(0,-.23),-h-.40*2.,.40,5,.155,.027,.35));f=max(f,.034-length(p-vec2(0,-.23)));
 float stem=(p.y<.13&&p.y>-.24)?.0095-p.x:-1.;f=max(f,stem);f=max(f,.016-length(p-vec2(.285,.155)));f=max(f,.013-length(p-vec2(.315,.105)));f=max(f,.011-length(p-vec2(.10,-.30)));
 float veins=max(max(fan_(p,vec2(0,.13),h-.42*3.,.42,7,.17,.0055,.30),leaf_(p,vec2(.012,-.05),.10,.25,.0055,.75)),max(leaf_(p,vec2(.012,.04),.62,.22,.005,.55),leaf_(p,vec2(.012,-.12),-.42,.20,.005,.55)));veins=max(veins,.006-abs(length((p-vec2(0,.13))*vec2(1.,.86))-.036));
 // The frame: two bows that meet above and below, with beads on them.
 float bow=.405*pow(abs(cos(3.14159*p.y)),1.25)+.010;float off=abs(p.x-bow)*.78;float frame=.0125-off;float k=p.y*22.;frame=max(frame,.021-length(vec2(off,(fract(k)-.5)/22.)));return vec3(f,veins,frame);}
// The same all over a tile, `n` flowers across, every other row moved on by a half.
vec3 damasks_(vec2 u,ivec2 n){vec2 p=u*vec2(n);vec3 a=damask_(fract(p)-.5);vec3 b=damask_(fract(p+.5)-.5);return max(a,b);}
