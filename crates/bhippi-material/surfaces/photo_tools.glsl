// What every surface does that is painted from a photograph.
// Its colours moved to another mean, with their tones further apart or nearer.
vec3 recolour(vec3 c,vec3 want,float strong){return want*pow(max(c/max(AVG,vec3(1e-4)),vec3(1e-3)),vec3(strong));}
// How far a colour is from grey towards green: moss and lichen on bark and stone.
float greens(vec3 c){float l=max(lum(c),1e-4);return smoothstep(.02,.30,(c.g-max(c.r,c.b))/l);}
