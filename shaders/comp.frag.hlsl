// 环境遮蔽 + 远处的雾
#include "post.hlsli"
float4 main(float2 v : TEXCOORD0) : SV_Target {
    float d = Z(v), o = 0.;
    float2 e = 1. / low, P = floor(v * low);
    for (int i = 0; i < 16; i++) {
        float a = i * 2.4 + dot(P, float2(.75, 1.31)), r = (2. + i * 1.5) * 9. / max(d, 3.);
        float k = d - Z(v + float2(cos(a), sin(a)) * r * e * unit);
        o += smoothstep(.03, .16, k) * (1. - smoothstep(.45, 1.1, k));
    }
    float3 c = at(v).rgb * lerp(1., .80, smoothstep(.10, .55, o / 16.) * step(d, 60.));
    float q = max(d - 21. - wide * 28., 0.), f = 1. - exp(-q * .022 - q * q * .0016);
    f *= 1. - .35 * wide;
    f = lerp(f * step(d, 110.), 1.12 * step(110., d) + f * step(d, 110.), step(.02, wide) * smoothstep(0., .3, wide));
    float3 fc = lerp(float3(.72, .70, .64), float3(.98, .90, .76), 1. - smoothstep(.15, .85, v.x));
    if (wide > .02) fc = lerp(fc, float3(.72, .71, .65), smoothstep(0., .5, wide));
    return float4(lerp(c, fc, min(f * .9, 1.)), 1.);
}
