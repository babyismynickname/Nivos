// 环境遮蔽 + 远处的雾。REAL：像真的光。WHY：给 why 用，par.w 是 7 时只算遮蔽
#include "post.hlsli"
#if defined(REAL) || defined(WHY)
#define REALISH
#endif
// 贴着的地方变暗：在表面上方半米的半球里撒点，被挡住几成
float corner(float2 v, float d, float2 frag) {
    float2 e = 1. / low;
    float3 p = place(v, d), a = place(v + float2(e.x, 0), Z(v + float2(e.x, 0))) - p, b = p - place(v - float2(e.x, 0), Z(v - float2(e.x, 0)));
    float3 c = place(v + float2(0, e.y), Z(v + float2(0, e.y))) - p, g = p - place(v - float2(0, e.y), Z(v - float2(0, e.y)));
    float3 n = normalize(cross(dot(a, a) < dot(b, b) ? a : b, dot(c, c) < dot(g, g) ? c : g));
    float phi = quad(frag) * 6.2831853, o = 0;
    for (int i = 0; i < 12; i++) {
        float h = 1 - (i + .5) / 12. * .86, t = i * 2.39996323 + phi, r = sqrt(1 - h * h);
        float3 dir = float3(cos(t) * r, h, sin(t) * r);
        float3 x = normalize(cross(abs(n.y) < .9 ? float3(0, 1, 0) : float3(1, 0, 0), n)), y = cross(n, x);
        float far_ = .5 * (frac(i * .618 + quad(frag)) * .85 + .15);
        float3 s = screen(p + n * .02 + (x * dir.x + n * dir.y + y * dir.z) * far_);
        float z = Z(s.xy);
        o += smoothstep(.02, .05, s.z - z) * smoothstep(1.1, .4, s.z - z);
    }
    return o / 12;
}
float4 main(float2 v : TEXCOORD0, float4 pos : SV_Position) : SV_Target {
    float d = Z(v), o = 0.;
    float2 e = 1. / low, P = floor(v * low);
#ifdef REALISH
    if (eye.w <= 0)
#endif
    for (int i = 0; i < 16; i++) {
        float a = i * 2.4 + dot(P, float2(.75, 1.31)), r = (2. + i * 1.5) * 9. / max(d, 3.);
        float k = d - Z(v + float2(cos(a), sin(a)) * r * e * unit);
        o += smoothstep(.03, .16, k) * (1. - smoothstep(.45, 1.1, k));
    }
    float4 raw = at(v);
    float3 c = raw.rgb * lerp(1., .80, smoothstep(.10, .55, o / 16.) * step(d, 60.));
#ifdef REALISH
    [branch] if (eye.w > 0) {
        c = raw.rgb;
        if (d < 60) { float k = 1 - corner(v, d, pos.xy); c *= lerp(1, k * k, .75 * eye.w); }
    }
    float fog = .9 * (1 - .45 * eye.w);
#else
    const float fog = .9;
#endif
#ifdef WHY
    if (par.w < 8) return float4(c, 1);
#endif
    float q = max(d - 21. - wide * 28., 0.), f = 1. - exp(-q * .022 - q * q * .0016);
    f *= 1. - .35 * wide;
    f = lerp(f * step(d, 110.), 1.12 * step(110., d) + f * step(d, 110.), step(.02, wide) * smoothstep(0., .3, wide));
    float3 fc = lerp(float3(.72, .70, .64), float3(.98, .90, .76), 1. - smoothstep(.15, .85, v.x));
    if (wide > .02) fc = lerp(fc, float3(.72, .71, .65), smoothstep(0., .5, wide));
    return float4(lerp(c, fc, min(f * fog, 1.)), 1.);
}
