// What every surface does that is painted from a photograph.
// Its colours moved to another mean, with their tones further apart or nearer.
vec3 recolour(vec3 c,vec3 want,float strong){return want*pow(max(c/max(AVG,vec3(1e-4)),vec3(1e-3)),vec3(strong));}
// How far a colour is from grey towards green: moss and lichen on bark and stone.
float greens(vec3 c){float l=max(lum(c),1e-4);return smoothstep(.02,.30,(c.g-max(c.r,c.b))/l);}
// The photograph as it is.
Pic taken(vec2 u,inout Surf s,vec3 want,float strong,float dry){Pic p=pic(u);s.col=recolour(p.col,want,strong);s.h=p.h;s.slope=p.slope;s.rough=sat(p.rough+dry);s.ao=mix(1.,p.ao,.6);return p;}
// Fills it from its lowest places up: earth between leaves, moss in joints.
void fills(vec2 u,inout Surf s,Pic p,float much,vec3 col,float rough,int n){if(much<=0.)return;float w=fbm(bend(u,ivec2(6),2,.5,n),ivec2(5),4,.6,n+3),g=vn(u,ivec2(260),n+5),l=mix(-.25,1.15,much)+w*.32,k=smoothstep(l+.05,l-.06,p.h+g*.05);
 s.col=mix(s.col,col*(.62+.62*g)*(.85+.3*w),k);s.rough=mix(s.rough,rough,k);s.slope=mix(s.slope,s.slope*.35+(vec2(g,vn(u.yx,ivec2(260),n+9))-.5)*.5,k);s.h=mix(s.h,max(s.h,l*.9),k);s.ao=mix(s.ao,1.,k*.7);}
// Rain on it: darker and smoother, and past the half of it water stands in the low places.
void rained(vec2 u,inout Surf s,Pic p,float wet,float drinks,int n){if(wet<=0.)return;float k=smoothstep(0.,.55,wet);s.col*=mix(vec3(1.),vec3(.50,.47,.45),k*drinks);s.rough=mix(s.rough,s.rough*.42+.05,k);
 float l=mix(-.4,.72,smoothstep(.45,1.,wet))+fbm(u,ivec2(3),4,.6,n)*.25,w=smoothstep(l+.03,l-.05,p.h);s.rough=mix(s.rough,.03,w);s.slope*=1.-w;s.h=mix(s.h,max(s.h,l),w);s.col*=mix(1.,.72,w);s.ao=mix(s.ao,1.,w);}
