// What the graphics card draws of a video. The processor's painter is the
// pattern (`draw`): the same sums, so that both look the same.
//
// Every pass fills one box of one picture. `n` holds the numbers of a pass;
// which one is which stands above each of them. Places count pixels from the
// upper left corner, and the middle of the first pixel is (0.5, 0.5).

cbuffer Numbers : register(b0) {
    float4 box;   // left, top, right, bottom of what is drawn
    float4 to;    // the size of what is drawn on, and one by its size
    float4 n[30];
};

Texture2D<float4> A : register(t0);
Texture2D<float4> B : register(t1);
Texture2D<float4> C : register(t2);
Texture2D<float4> D : register(t3);
Texture2D<float4> E : register(t4);
SamplerState soft : register(s0);

static const float3 BRIGHT = float3(0.3, 0.59, 0.11);
static const float TAU = 6.283185307179586;

float4 corner(uint i : SV_VertexID) : SV_Position {
    float2 p = float2((i & 1) ? box.z : box.x, (i & 2) ? box.w : box.y);
    return float4(p.x * to.z * 2 - 1, 1 - p.y * to.w * 2, 0, 1);
}

// ------------------------------------------------------- pictures by size

// A picture is `seen` pixels large and lies at the corner of something that
// may be larger; `one` is one by the size of that.

// Between four pixels. Beyond the edge it goes on as its last pixels are.
float4 between(Texture2D<float4> t, float2 at, float2 seen, float2 one) {
    return t.SampleLevel(soft, clamp(at, 0.5, max(seen - 0.5, 0.5)) * one, 0);
}

// The mean of all that a new pixel covers: from `at` on, `step` wide. Two
// neighbours are fetched at once, from the place between them where each
// counts as much as it should.
float4 covered(Texture2D<float4> t, float2 at, float2 step, float2 seen, float2 one) {
    float2 end = min(at + step, seen);
    int2 first = (int2)floor(at + 1e-3), last = (int2)ceil(end - 1e-3) - 1;
    float4 sum = 0;
    float all = 0;
    [loop] for (int y = first.y; y <= last.y; y += 2) {
        float v0 = saturate(min(y + 1, end.y) - max(y, at.y));
        float v1 = saturate(min(y + 2, end.y) - max(y + 1, at.y));
        float v = v0 + v1;
        float py = y + 0.5 + v1 / max(v, 1e-6);
        [loop] for (int x = first.x; x <= last.x; x += 2) {
            float u0 = saturate(min(x + 1, end.x) - max(x, at.x));
            float u1 = saturate(min(x + 2, end.x) - max(x + 1, at.x));
            float u = u0 + u1;
            float px = x + 0.5 + u1 / max(u, 1e-6);
            sum += between(t, float2(px, py), seen, one) * (u * v);
            all += u * v;
        }
    }
    return sum / max(all, 1e-6);
}

// Smaller: the mean. Larger: in between.
float4 fitted(Texture2D<float4> t, float2 at, float2 step, float2 seen, float2 one) {
    if (step.x < 1 || step.y < 1) return between(t, at, seen, one);
    if (step.x == 1 && step.y == 1) return t.Load(int3(clamp(at, 0, seen - 1), 0));
    return covered(t, at - step * 0.5, step, seen, one);
}

// A little of all that is no further than `reach`, the most of what is near.
// `at` is the middle.
float4 taken(Texture2D<float4> t, float2 at, float2 reach, float2 seen, float2 one) {
    at = clamp(at, 0.5, seen - 0.5);
    if (reach.x <= 1 && reach.y <= 1) return t.SampleLevel(soft, at * one, 0);
    int2 first = (int2)max(ceil(at - reach - 0.5), 0);
    int2 last = (int2)min(floor(at + reach - 0.5), seen - 1);
    float4 sum = 0;
    float all = 0;
    [loop] for (int y = first.y; y <= last.y; y += 2) {
        float v0 = max(1 - abs(y + 0.5 - at.y) / reach.y, 0);
        float v1 = y < last.y ? max(1 - abs(y + 1.5 - at.y) / reach.y, 0) : 0;
        float v = v0 + v1;
        float py = y + 0.5 + v1 / max(v, 1e-6);
        [loop] for (int x = first.x; x <= last.x; x += 2) {
            float u0 = max(1 - abs(x + 0.5 - at.x) / reach.x, 0);
            float u1 = x < last.x ? max(1 - abs(x + 1.5 - at.x) / reach.x, 0) : 0;
            float u = u0 + u1;
            float px = x + 0.5 + u1 / max(u, 1e-6);
            sum += t.SampleLevel(soft, float2(px, py) * one, 0) * (u * v);
            all += u * v;
        }
    }
    return sum / max(all, 1e-6);
}

// ------------------------------------------------------------ colours

// What a grade does (`colour::Sum`), from n[first] on. `c` is what it is
// without anything shining through.
float3 sum_of(uint first, float3 c) {
    float3 x = max(float3(dot(n[first].xyz, c), dot(n[first + 1].xyz, c),
        dot(n[first + 2].xyz, c)) + float3(n[first].w, n[first + 1].w, n[first + 2].w), 0);
    float l = dot(x, BRIGHT);
    float low = n[first + 3].w, high = n[first + 4].w;
    float s = saturate((l - low) / max(high - low, 1e-9));
    float t = high > low ? s * s * (3 - 2 * s) : (1 - l) * (1 - l);
    return x * (n[first + 3].xyz + n[first + 4].xyz * t) + l * n[first + 5].xyz
        + n[first + 6].xyz + n[first + 7].xyz * t;
}

float4 graded(uint first, float4 p, bool clear, float much) {
    float a = clear ? p.a : 1;
    float k = clear ? 1 / max(p.a, 1.0 / 255) : 1;
    float3 v = clamp(sum_of(first, p.rgb * k) * a, 0, a);
    return float4(lerp(p.rgb, v, much), p.a);
}

// ------------------------------------------------------------- pictures

// A picture of a film. n[0]: how large its brightness is, and one by the
// size of what it lies in; n[1]: where it begins, and how far from one pixel
// to the next; n[2]: the same as n[0] for its colours; n[3]: the colours lie
// beside each other, something shines through, a grade is done, how much of
// it all; n[4..6]: red, green, blue from both; n[7..14] the grade.
float4 film(float4 p : SV_Position) : SV_Target {
    float2 at = n[1].xy + p.xy * n[1].zw;
    float y = fitted(A, at, n[1].zw, n[0].xy, n[0].zw).r;
    float2 at2 = at * 0.5, step2 = n[1].zw * 0.5;
    float2 c;
    if (n[3].x > 0) {
        c = fitted(B, at2, step2, n[2].xy, n[2].zw).rg;
    } else {
        c.x = fitted(B, at2, step2, n[2].xy, n[2].zw).r;
        c.y = fitted(C, at2, step2, n[2].xy, n[2].zw).r;
    }
    float4 from = float4(y, c, 1);
    float4 v = float4(saturate(float3(dot(n[4], from), dot(n[5], from), dot(n[6], from))), 1);
    if (n[3].y > 0) {
        v.a = fitted(D, at, n[1].zw, n[0].xy, n[0].zw).r;
        v.rgb = min(v.rgb, v.a);
    }
    if (n[3].z > 0) v = graded(7, v, n[3].y > 0, 1);
    return v * n[3].w;
}

// A picture of a film at another size and upright: the mean of all that a
// pixel covers. n[0]: how large it is; n[1].xy: how much of it one pixel is;
// n[2]: from a place on the new one to the same on the old one, for x and for
// y; n[3]: where the corner of the new one lies on the old one, and how many
// times as bright it gets.
float4 shrink(float4 p : SV_Position) : SV_Target {
    float2 at = p.xy * to.zw;
    at = float2(dot(n[2].xy, at), dot(n[2].zw, at)) + n[3].xy;
    return fitted(A, at * n[0].xy, n[1].xy, n[0].xy, n[0].zw) * n[3].z;
}

// Colours of what is there. n[0]: something shines through, how much;
// n[7..14] the grade.
float4 grade(float4 p : SV_Position) : SV_Target {
    return graded(7, A.Load(int3(p.xy, 0)), n[0].x > 0, n[0].y);
}

// The same at another place, pixel for pixel. n[0]: where its corner lies,
// how much.
float4 put(float4 p : SV_Position) : SV_Target {
    return A.Load(int3(p.xy - n[0].xy, 0)) * n[0].z;
}

// Laid at its place without being turned. n[0]: its edges: left, right, top,
// bottom; n[1]: which pixel of it lies at 0, and how far to the next; n[2]:
// how large it is, one by what it lies in; n[3]: how far each pixel reaches,
// how much.
float4 straight(float2 p) {
    float2 end = min(p + 0.5, n[0].yw), from = max(p - 0.5, n[0].xz);
    float2 cover = saturate(end - from);
    float4 v = taken(A, n[1].xy + p * n[1].zw, n[3].xy, n[2].xy, n[2].zw);
    return v * (cover.x * cover.y * n[3].z);
}

// Laid at its place and turned. n[0]: around what, the cosine, the sine;
// n[1]: its edges from there; n[2], n[3] as above; n[4]: its middle and how
// far one step in it is.
float4 turned(float2 p) {
    float2 d = p - n[0].xy;
    float2 q = float2(d.x * n[0].z + d.y * n[0].w, d.y * n[0].z - d.x * n[0].w);
    float2 cover = saturate(min(q - n[1].xz, n[1].yw - q) + 0.5);
    float4 v = taken(A, n[4].xy + q * n[4].zw, n[3].xy, n[2].xy, n[2].zw);
    return v * (cover.x * cover.y * n[3].z);
}

float4 lay(float4 p : SV_Position) : SV_Target { return straight(p.xy); }
float4 lay_turned(float4 p : SV_Position) : SV_Target { return turned(p.xy); }

// Where the card cannot mix by itself: B is what lies there so far, its
// corner at n[29].xy.
float4 multiplied(float4 s, float4 d) {
    return float4(s.rgb * d.rgb + s.rgb * (1 - d.a) + d.rgb * (1 - s.a), s.a + d.a - s.a * d.a);
}
float4 overlaid(float4 s, float4 d) {
    float3 low = 2 * s.rgb * d.rgb, high = s.a * d.a - 2 * (s.a - s.rgb) * (d.a - d.rgb);
    float3 both = 2 * d.rgb <= d.a ? low : high;
    return float4(both + s.rgb * (1 - d.a) + d.rgb * (1 - s.a), s.a + d.a - s.a * d.a);
}
float4 under(float2 p) { return B.Load(int3(p - n[29].xy, 0)); }

float4 lay_multiply(float4 p : SV_Position) : SV_Target {
    return multiplied(straight(p.xy), under(p.xy));
}
float4 lay_overlay(float4 p : SV_Position) : SV_Target {
    return overlaid(straight(p.xy), under(p.xy));
}
float4 turned_multiply(float4 p : SV_Position) : SV_Target {
    return multiplied(turned(p.xy), under(p.xy));
}
float4 turned_overlay(float4 p : SV_Position) : SV_Target {
    return overlaid(turned(p.xy), under(p.xy));
}
float4 put_multiply(float4 p : SV_Position) : SV_Target {
    return multiplied(A.Load(int3(p.xy - n[0].xy, 0)) * n[0].z, under(p.xy));
}
float4 put_overlay(float4 p : SV_Position) : SV_Target {
    return overlaid(A.Load(int3(p.xy - n[0].xy, 0)) * n[0].z, under(p.xy));
}

// A part of a picture at another size. n[1], n[2], n[3].xy as for `lay`.
float4 stretch(float4 p : SV_Position) : SV_Target {
    return taken(A, n[1].xy + p.xy * n[1].zw, n[3].xy, n[2].xy, n[2].zw);
}

// ---------------------------------------------------------------- soft

// n[0]: how large it is, one by what it lies in.

// Half the size: each pixel is four old ones.
float4 halve(float4 p : SV_Position) : SV_Target {
    return between(A, p.xy * 2, n[0].xy, n[0].zw);
}

// A quarter.
float4 quarter(float4 p : SV_Position) : SV_Target {
    float2 at = p.xy * 4;
    return 0.25 * (between(A, at + float2(-1, -1), n[0].xy, n[0].zw)
        + between(A, at + float2(1, -1), n[0].xy, n[0].zw)
        + between(A, at + float2(-1, 1), n[0].xy, n[0].zw)
        + between(A, at + float2(1, 1), n[0].xy, n[0].zw));
}

// One way of a blur. n[1]: the way, how much of the pixel itself, how many
// pairs; n[2..]: for two pairs how far away and how much.
float4 blur(float4 p : SV_Position) : SV_Target {
    float4 v = between(A, p.xy, n[0].xy, n[0].zw) * n[1].z;
    [loop] for (uint i = 0; i < (uint)n[1].w; i++) {
        float2 by = (i & 1) ? n[2 + i / 2].zw : n[2 + i / 2].xy;
        v += (between(A, p.xy + n[1].xy * by.x, n[0].xy, n[0].zw)
            + between(A, p.xy - n[1].xy * by.x, n[0].xy, n[0].zw)) * by.y;
    }
    return v;
}

// How bright a small picture is where it is not empty: one number.
float4 brightness(float4 p : SV_Position) : SV_Target {
    float4 sum = 0;
    [loop] for (int y = 0; y < (int)n[0].y; y++) {
        [loop] for (int x = 0; x < (int)n[0].x; x++) sum += A.Load(int3(x, y, 0));
    }
    return dot(sum.rgb, BRIGHT) / max(sum.a, 1.0 / 255);
}

// The shine of four blurs together. n[i]: how much of it, how many of its
// pixels one of these is (both ways), nothing; n[4 + i] as n[0] above.
float4 shine(float4 p : SV_Position) : SV_Target {
    return between(A, p.xy * n[0].yz, n[4].xy, n[4].zw) * n[0].x
        + between(B, p.xy * n[1].yz, n[5].xy, n[5].zw) * n[1].x
        + between(C, p.xy * n[2].yz, n[6].xy, n[6].zw) * n[2].x
        + between(D, p.xy * n[3].yz, n[7].xy, n[7].zw) * n[3].x;
}

// A is the picture, B the shine, C how bright the picture is. n[0] of the
// shine, n[1]: how much, something shines through, how many pixels of the
// shine one of these is.
float4 glow(float4 p : SV_Position) : SV_Target {
    float4 v = A.Load(int3(p.xy, 0));
    float3 light = between(B, p.xy * n[1].zw, n[0].xy, n[0].zw).rgb;
    float from = max(0.9 * C.Load(int3(0, 0, 0)).r, 0.10), much = n[1].x;
    float3 on = min(max(light - from, 0) * light * 3.2 * much, 1);
    if (n[1].y > 0) on = min(on * v.a + min(light * 2.2 * much, 1) * (1 - v.a), 1);
    float3 all = v.rgb + on, x = all * 1.25;
    float3 e = 1 + x * (1 + x * (0.5 + x * (1.0 / 6 + x / 24)));
    return float4(min(all + (1 - 1 / e - all) * 0.35 * much, 1), v.a);
}

// A is the picture, B a soft one. n[0] of the soft one, n[1]: how much,
// how many pixels of the soft one a pixel is.
float4 sharpen(float4 p : SV_Position) : SV_Target {
    float4 v = A.Load(int3(p.xy, 0));
    float3 s = between(B, p.xy * n[1].yz, n[0].xy, n[0].zw).rgb;
    return float4(clamp(v.rgb + (v.rgb - s) * n[1].x, 0, max(v.rgb, v.a)), v.a);
}

// ------------------------------------------------------ light and shadow

float outside(float2 at, float2 edge) {
    return smoothstep(edge.x, edge.y, length(at));
}

float4 times(float4 v, float by) {
    return float4(min(v.rgb * by, max(v.rgb, v.a)), v.a);
}

// n[1].x: how much.
float4 vignette(float4 p : SV_Position) : SV_Target {
    float out_there = outside(p.xy * to.zw - 0.5, float2(0.28, 0.88) / 1.32);
    return times(A.Load(int3(p.xy, 0)), 1 - 0.92 * n[1].x * out_there);
}

// n[1]: how much, where, how far.
float4 spot(float4 p : SV_Position) : SV_Target {
    float2 at = p.xy * to.zw - n[1].yz;
    at.x *= to.x * to.w;
    float x = (1 - outside(at, n[1].w * float2(0.35, 1.15))) * n[1].x * 1.7;
    return times(A.Load(int3(p.xy, 0)), exp2(x));
}

// Warm light from outside the picture. n[1]: how much, how far it wandered.
float4 leak(float4 p : SV_Position) : SV_Target {
    float2 at = float2(p.x * to.z, 1 - p.y * to.w);
    float much = n[1].x, a = n[1].y;
    float right = exp(-length((at - float2(1.02, 0.10 + 0.7 * a)) * float2(1.2, 0.9)) * 2.6);
    float left = exp(-length((at - float2(-0.05, 0.95 - 0.4 * a)) * float2(1.3, 1.0)) * 3.2);
    float k = (right + 0.6 * left) * much * 0.78;
    float3 warm = float3(1, 0.36 + 0.26 * at.y, 0.14 + 0.16 * at.y);
    float4 v = A.Load(int3(p.xy, 0));
    return float4(min(v.rgb + min(k * warm, 1) * v.a, max(v.rgb, v.a)), v.a);
}

// ------------------------------------------------------------------ film

// Film has another grain in each of its pictures. B is the noise. n[1]: how
// much, how large one speck is; n[2]: where in the noise it begins.
float4 grain(float4 p : SV_Position) : SV_Target {
    int2 at = (int2)(floor((p.xy - 0.5) / n[1].y + 1e-4) + n[2].xy) & 511;
    float noise = B.Load(int3(at, 0)).r;
    float4 v = A.Load(int3(p.xy, 0));
    float more = noise * n[1].x * 0.17 * max(v.a - 0.55 * dot(v.rgb, BRIGHT), 0);
    return float4(min(max(v.rgb + more, 0), max(v.rgb, v.a)), v.a);
}

// Black bars. n[1]: at the sides, how wide one is, how long that way is.
float4 bars(float4 p : SV_Position) : SV_Target {
    float at = n[1].x > 0 ? p.x : p.y;
    float seen = saturate(min(at + 0.5 - n[1].y, n[1].z - n[1].y - (at - 0.5)));
    return lerp(float4(0, 0, 0, 1), A.Load(int3(p.xy, 0)), seen);
}

// n[1].x: so many steps.
float4 posterise(float4 p : SV_Position) : SV_Target {
    float4 v = A.Load(int3(p.xy, 0));
    float a = max(v.a, max(v.r, max(v.g, v.b))), many = n[1].x;
    float3 c = floor(min(v.rgb * many / max(a, 1.0 / 255) + 1e-4, many - 0.01));
    return float4(c / (many - 1) * a, v.a);
}

// The mean of each square. n[1].x: how wide one is.
float4 squares(float4 p : SV_Position) : SV_Target {
    float2 here = floor(p.xy);
    int2 from = (int2)min(floor(here * n[1].x + 0.5), n[0].xy);
    int2 end = (int2)min(floor((here + 1) * n[1].x + 0.5), n[0].xy);
    end = max(end, from + 1);
    return covered(A, from, end - from, n[0].xy, n[0].zw);
}

// Each pixel gets the one of its square.
float4 pixelate(float4 p : SV_Position) : SV_Target {
    float2 at = floor((p.xy - 0.5) / n[1].x);
    // Where one begins is rounded: it may be the next one already.
    at += floor((at + 1) * n[1].x + 0.5) <= p.xy - 0.5;
    at -= floor(at * n[1].x + 0.5) > p.xy - 0.5;
    return A.Load(int3(at, 0));
}

// Red a little larger, blue a little smaller. n[1]: where red begins and how
// far to the next pixel, n[2]: the same for blue; n[3]: how far they reach.
float4 split(float4 p : SV_Position) : SV_Target {
    float4 v = A.Load(int3(p.xy, 0));
    float4 r = taken(A, n[1].xy + p.xy * n[1].zw, n[3].xy, n[0].xy, n[0].zw);
    float4 b = taken(A, n[2].xy + p.xy * n[2].zw, n[3].zw, n[0].xy, n[0].zw);
    return float4(r.r, v.g, b.b, max(v.a, max(r.a, b.a)));
}

// ----------------------------------------------------------------- shape

// n[1].x: which side stays: left, right, the upper one, the lower one.
float4 mirror(float4 p : SV_Position) : SV_Target {
    float2 at = p.xy, other = to.xy - p.xy;
    uint side = (uint)n[1].x;
    if (side == 0 && at.x > other.x) at.x = other.x;
    if (side == 1 && at.x < other.x) at.x = other.x;
    if (side == 2 && at.y > other.y) at.y = other.y;
    if (side == 3 && at.y < other.y) at.y = other.y;
    return A.Load(int3(at, 0));
}

// n[1]: across, down.
float4 flip(float4 p : SV_Position) : SV_Target {
    float2 other = to.xy - p.xy;
    return A.Load(int3(n[1].x > 0 ? other.x : p.x, n[1].y > 0 ? other.y : p.y, 0));
}

// The picture swims. n[1]: how long a wave is, how far it goes; n[2]: how
// far the rows and the columns are on their way.
float swing(float at, float far, float turns) {
    return sin((at / n[1].x + turns) * TAU) * far * n[1].y;
}
float4 wave(float4 p : SV_Position) : SV_Target {
    float y = p.y - 0.5 + swing(p.x, 0.015, n[2].y);
    float up = floor(y), part = y - up;
    float2 rows = clamp(float2(up, up + 1), 0, n[0].y - 1) + 0.5;
    float4 a = between(A, float2(p.x + swing(rows.x, 0.03, n[2].x), rows.x), n[0].xy, n[0].zw);
    float4 b = between(A, float2(p.x + swing(rows.y, 0.03, n[2].x), rows.y), n[0].xy, n[0].zw);
    return lerp(a, b, part);
}

// The colour that goes. n[1]: its way in the circle of colours, from where to
// where; n[2].x: how much of its shine goes.
float4 green_screen(float4 p : SV_Position) : SV_Target {
    static const float HALF = 0.8660254;
    float4 v = A.Load(int3(p.xy, 0));
    float2 k = n[1].xy;
    float3 own = float3(k.x * 2 / 3, -k.x / 3 + k.y / (2 * HALF), -k.x / 3 - k.y / (2 * HALF));
    float a = max(v.a, max(v.r, max(v.g, v.b)));
    float3 c = v.rgb / max(a, 1.0 / 255);
    float2 at = float2(c.r - 0.5 * (c.g + c.b), HALF * (c.g - c.b));
    float along = dot(at, k), across = abs(at.y * k.x - at.x * k.y);
    float light = max(max(c.r, max(c.g, c.b)), 0.12);
    float more = max(along - across * 0.6, 0);
    float t = saturate((more / light - n[1].z) / (n[1].w - n[1].z));
    float stays = 1 - t * t * (3 - 2 * t);
    return float4(saturate(c - own * more * n[2].x) * stays * a, stays * v.a);
}

// ------------------------------------------------- from one to the next

// A is the first one, B the second. n[1].x: how far it is.

float4 dissolve(float4 p : SV_Position) : SV_Target {
    int3 at = int3(p.xy, 0);
    return lerp(A.Load(at), B.Load(at), n[1].x);
}

// Into the dark. n[1].x: how much light is left.
float4 dip(float4 p : SV_Position) : SV_Target {
    return float4(A.Load(int3(p.xy, 0)).rgb * n[1].x, 1);
}

// n[1].x: so many pixels.
float4 push(float4 p : SV_Position) : SV_Target {
    float x = p.x + n[1].x;
    return x < to.x ? A.Load(int3(x, p.y, 0)) : B.Load(int3(x - to.x, p.y, 0));
}

// n[1]: how far, where the second one begins, how far the first one moved.
float4 slide(float4 p : SV_Position) : SV_Target {
    if (p.x >= n[1].y) return B.Load(int3(p.x - n[1].y, p.y, 0));
    float e = n[1].x, edge = 1 - e;
    float dark = saturate(1 - 0.55 * e - 0.35 * exp((p.x * to.z - edge) * 14) * edge);
    float4 v = A.Load(int3(min(p.x + n[1].z, to.x - 0.5), p.y, 0));
    return float4(v.rgb * dark, v.a);
}

float4 wipe(float4 p : SV_Position) : SV_Target {
    int3 at = int3(p.xy, 0);
    return lerp(A.Load(at), B.Load(at), smoothstep(-0.1, 0.1, n[1].x * 1.2 - 0.1 - p.x * to.z));
}

// Through the first one into the second, both smeared by the speed. n[1]:
// how much of the second, how large both are; n[2].xy: so many times larger
// each of eight pictures is than the one before.
float4 rush(Texture2D<float4> t, float2 p, float large, float more) {
    float4 sum = 0;
    float k = large;
    [unroll] for (int i = 0; i < 8; i++) {
        float2 at = (p - to.xy * 0.5) / k + to.xy * 0.5;
        // Smaller than it is: no pixel may be left out.
        sum += k < 1 ? taken(t, at, 1 / k, n[0].xy, n[0].zw) : between(t, at, n[0].xy, n[0].zw);
        k *= more;
    }
    return sum / 8;
}
float4 zoom(float4 p : SV_Position) : SV_Target {
    float4 v = 0;
    if (n[1].x < 1) v += rush(A, p.xy, n[1].y, n[2].x) * (1 - n[1].x);
    if (n[1].x > 0) v += rush(B, p.xy, n[1].z, n[2].y) * n[1].x;
    return v;
}

// A round hole that opens. n[1]: how much light is left of the first, from
// where to where its edge goes.
float4 iris(float4 p : SV_Position) : SV_Target {
    int3 at = int3(p.xy, 0);
    float2 far = p.xy * to.zw - 0.5;
    far.x *= to.x * to.w;
    float4 v = A.Load(at);
    return lerp(B.Load(at), float4(v.rgb * n[1].x, v.a), outside(far, n[1].yz));
}

// A broken signal. n[1].x: how far the colours come apart; n[2..7]: how far
// each of 22 bands jumps; n[8..10]: which of 9 bands show the second one.
float4 glitch(float4 p : SV_Position) : SV_Target {
    uint y = (uint)p.y, h = (uint)to.y;
    uint band = y * 22 / h, other = y * 9 / h;
    float by = n[2 + band / 4][band % 4];
    bool second = n[8 + other / 4][other % 4] > 0;
    uint w = (uint)to.x, x = (uint)p.x + (uint)by, far = (uint)n[1].x;
    int3 g = int3(x % w, y, 0), r = int3((x + far) % w, y, 0), b = int3((x + w - far) % w, y, 0);
    float4 pr, pg, pb;
    if (second) {
        pr = B.Load(r); pg = B.Load(g); pb = B.Load(b);
    } else {
        pr = A.Load(r); pg = A.Load(g); pb = A.Load(b);
    }
    return float4(pr.r, pg.g, pb.b, max(pg.a, max(pr.a, pb.a)));
}

// Fire eats through the first one. n[1]: how far it is, how much light;
// n[2].x: one by the height.
uint dice(uint i) {
    uint v = (i * 0x9e3779b9u) ^ 0x5bd1e995u;
    v = (v ^ (v >> 15)) * 0x85ebca6bu;
    v = (v ^ (v >> 15)) * 0xc2b2ae35u;
    return v ^ (v >> 16);
}
float cloud(float2 at) {
    float2 cell = floor(at), t = at - cell;
    t = t * t * (3 - 2 * t);
    uint2 c = (uint2)cell;
    float4 k = float4(dice(c.x * 7919 + c.y * 104729), dice((c.x + 1) * 7919 + c.y * 104729),
        dice(c.x * 7919 + (c.y + 1) * 104729), dice((c.x + 1) * 7919 + (c.y + 1) * 104729));
    k /= 4294967295.0;
    return lerp(lerp(k.x, k.y, t.x), lerp(k.z, k.w, t.x), t.y);
}
float4 burn(float4 p : SV_Position) : SV_Target {
    int3 at = int3(p.xy, 0);
    float2 place = (p.xy - 0.5) * n[2].x;
    float v = cloud(place * 3.2) * 0.65 + cloud(place * 8) * 0.35;
    float edge = n[1].x;
    float t = saturate((edge - 0.02 - v) / 0.08);
    t = t * t * (3 - 2 * t);
    float z = (v - edge + 0.02) * 9;
    z *= z;
    float fire = n[1].y / (1 + z * (1 + z * (0.5 + z * (1.0 / 6 + z / 24))));
    return min(lerp(A.Load(at), B.Load(at), t) + fire * float4(1, 0.42, 0.10, 0), 1);
}

// Thinner: the mean of so many beside each other. n[1].x: how many.
float4 thin(float4 p : SV_Position) : SV_Target {
    float x = floor(p.x) * n[1].x;
    return covered(A, float2(x, p.y - 0.5), float2(n[1].x, 1), n[0].xy, n[0].zw);
}

// A pan so fast that everything is only stripes: both lie beside each other,
// their ends go on. A and B are thinner, n[1].x of their pixels in one.
// n[1]: that, where the first pixel begins, how far each reaches.
float4 whip(float4 p : SV_Position) : SV_Target {
    float k = n[1].x, wide = n[1].z, w = to.x;
    float from = floor(p.x) + n[1].y, end = from + wide;
    int first = (int)floor(from / k), last = (int)ceil(end / k) - 1;
    int thin_w = (int)n[0].x;
    float4 sum = 0;
    float all = 0;
    [loop] for (int i = first; i <= last; i++) {
        // The second one begins where the first one ends, in the middle of a
        // thin pixel maybe.
        float a = max(i * k, from), b = min((i + 1) * k, end);
        float in_a = max(min(b, w) - a, 0), in_b = max(b - max(a, w), 0);
        if (in_a > 0) sum += A.Load(int3(clamp(i, 0, thin_w - 1), p.y, 0)) * in_a;
        if (in_b > 0) {
            int j = (int)floor(((a + b) * 0.5 - w) / k);
            sum += B.Load(int3(clamp(j, 0, thin_w - 1), p.y, 0)) * in_b;
        }
        all += in_a + in_b;
    }
    return sum / max(all, 1e-6);
}

// ------------------------------------------------------- for an encoder

// n[0]: how large the picture is; what is larger goes on as its last pixels
// are. n[1], n[2]: how much of red, green and blue, and what is added.
float4 nv12_light(float4 p : SV_Position) : SV_Target {
    float3 v = A.Load(int3(min(p.xy, n[0].xy - 0.5), 0)).rgb;
    return dot(n[1].xyz, v) + n[1].w;
}
float4 nv12_colour(float4 p : SV_Position) : SV_Target {
    int2 at = (int2)p.xy * 2, last = (int2)n[0].xy - 1;
    float3 v = A.Load(int3(min(at, last), 0)).rgb + A.Load(int3(min(at + int2(1, 0), last), 0)).rgb
        + A.Load(int3(min(at + int2(0, 1), last), 0)).rgb + A.Load(int3(min(at + 1, last), 0)).rgb;
    v *= 0.25;
    return float4(dot(n[1].xyz, v) + n[1].w, dot(n[2].xyz, v) + n[2].w, 0, 0);
}
