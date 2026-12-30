//! The program that paints one tile of a surface, for a reader of GLSL 450
//! (naga, as wgpu has it). The page's painter (`docs/vehicles/viewer/matgl.js`)
//! says the same in GLSL ES 3.
//!
//! Group 0: 0 what is set (`Told`: settings, colours, then the surface's own
//! size in metres and one over the picture's side), 1 to 3 the photograph's
//! pictures, 4 how they are read. Three pictures come out: colour and how open it is; height,
//! roughness, metal and what is there; glow, shine and slopes.

use crate::surface::Surface;

/// How a surface is read from a photograph.
const PICTURE: &str = "
layout(set=0,binding=1)uniform texture2D tPicA;layout(set=0,binding=2)uniform texture2D tPicB;layout(set=0,binding=3)uniform texture2D tPicC;layout(set=0,binding=4)uniform sampler sPic;
struct Pic{vec3 col;float h;float rough;float ao;vec2 slope;};
Pic pic(vec2 u){u.y=1.-u.y;Pic p;vec4 a=texture(sampler2D(tPicA,sPic),u);vec4 b=texture(sampler2D(tPicB,sPic),u);vec4 c=texture(sampler2D(tPicC,sPic),u);p.col=a.rgb;vec2 e=clamp(b.xy*2.-1.,-.99,.99);p.slope=e/sqrt(1.-e*e);p.h=b.z;p.rough=c.r;p.ao=c.g;return p;}
";

/// Four looks in every point, so that thin things stay whole.
const MAIN: &str = "
Surf one(vec2 u){Surf s;s.slope=vec2(0);s.col=vec3(.5);s.h=.5;s.rough=.5;s.metal=0.;s.ao=1.;s.alpha=1.;s.glow=0.;s.spec=1.;surface(u,s);return s;}
void main(){vec2 p=gl_FragCoord.xy;vec4 a=vec4(0);vec4 b=vec4(0);vec4 c=vec4(0);
 for(int i=0;i<4;i++){vec2 d=i==0?vec2(-.125,-.375):i==1?vec2(.375,-.125):i==2?vec2(.125,.375):vec2(-.375,.125);Surf s=one((p+d)*uPaint.y);a+=vec4(max(s.col,vec3(0)),clamp(s.ao,0.,1.));b+=vec4(s.h,clamp(s.rough,0.,1.),clamp(s.metal,0.,1.),clamp(s.alpha,0.,1.));c+=vec4(clamp(s.glow,0.,1.),clamp(s.spec,0.,2.),s.slope);}
 o0=a*.25;o1=b*.25;o2=c*.25;}
";

/// Clouds, streaks, fine grain and blots. Every value comes as often as any
/// other: half a slider covers half the place.
const NOISE: &str = "
void main(){vec2 u=gl_FragCoord.xy*uPaint.y;float a=fb(bend(u,ivec2(3),3,.6,3),ivec2(3),6,.62,5);float b=sat(.5+.55*fbm(u+vec2(0,.01*gn(u,ivec2(5),7)),ivec2(14,3),6,.66,9)+.25*fbm(u,ivec2(60,5),3,.6,11));float c=fb(u,ivec2(30),4,.74,13);float d=sat(max(spots(bend(u,ivec2(20),2,.4,15),ivec2(11),.5,.15,17),spots(u+.3,ivec2(29),.5,.2,19)));
 a=smoothstep(.0,1.,sat((a-.5)*1.35+.5));b=sat((b-.5)*1.25+.5);c=sat((c-.5)*1.3+.5);o0=vec4(a,b,c,d);}
";

/// What stands before every program: its pictures and what it is told.
fn head(pictures: usize) -> String {
    let mut out = String::from("#version 450\n");
    for i in 0..pictures {
        out.push_str(&format!("layout(location={i})out vec4 o{i};"));
    }
    out.push_str(
        "\nlayout(set=0,binding=0)uniform Told{vec4 uS[8];vec4 uC[6];vec4 uPaint;};\n\
         #define uSize uPaint.x\n",
    );
    out
}

/// The program of the noise that masks are made of: one picture, four kinds.
pub fn noise(tools: &str) -> String {
    [&head(1), tools, NOISE].concat()
}

/// The whole program. `parts` are the helpers that it needs, one after the
/// other.
pub fn paint(tools: &str, parts: &[&str], s: &Surface) -> String {
    let mut out = head(3);
    out.push_str(tools);
    if let Some(p) = &s.picture {
        let [r, g, b] = p.mean;
        out.push_str(PICTURE);
        out.push_str(&format!("const vec3 AVG=vec3({r:.5},{g:.5},{b:.5});\n"));
    }
    for part in parts {
        out.push('\n');
        out.push_str(part);
    }
    out.push('\n');
    for (i, q) in s.sets.iter().enumerate() {
        out.push_str(&format!("#define {} uS[{}].{}\n", q.key, i / 4, &"xyzw"[i % 4..=i % 4]));
    }
    for (i, q) in s.colors.iter().enumerate() {
        out.push_str(&format!("#define c_{} uC[{i}].xyz\n", q.key));
    }
    out.push_str(&s.code);
    out.push_str(MAIN);
    out
}
