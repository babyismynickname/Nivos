// 最后一步：缩到窗口大小（边缘变平滑）+ 远近虚化 + 泛光 + 光束 + 调色。WHY：给 why 用，par.w 是 9 时不调色
#include "post.hlsli"
TEX(2, glow)
float4 main(float2 v : TEXCOORD0) : SV_Target {
    float focus = par.y, d = Z(v);
    float b = clamp(max((d - focus - 6.5) * .05 * (1. - wide * .9), (focus - 4.6 - d) * .35), 0., 1.);
    float3 c;
    b *= .6;
    if (b < .04) c = at(v).rgb;
    else {
        c = 0; float w = 0.;
        for (int i = 0; i < 28; i++) {
            float a = i * 2.39996, r = sqrt((i + .5) / 28.) * b * .0072;
            float2 p = v + float2(cos(a) * res.y / res.x, sin(a)) * r;
            float k = (Z(p) < focus + 3. && d > focus + 3.) ? .12 : 1.;
            c += at(p).rgb * k; w += k;
        }
        c /= w;
    }
    c += glow.SampleLevel(s_glow, float2(v.x, 1 - v.y), 0).rgb * 1.25;
    float2 s = sun.xy - v;
    float g = 0.;
    for (int j = 0; j < 24; j++) g += smoothstep(26. + wide * 60., 60. + wide * 60., Z(v + s * j / 24. * .72));
    float ray = g / 24., ang = atan2(s.y * res.y / res.x, s.x);
    c += float3(1., .66, .30) * ray * (1. - smoothstep(0., .4, wide)) * (.16 + .10 * sin(ang * 23.) * sin(ang * 9. + 1.)) * (1. - smoothstep(.05, 1.25, length(s)));
#ifdef WHY
    if (par.w >= 10) {
#endif
    [branch] if (eye.w > 0) { // 像真的光要留住亮处和暗处的层次：整体提亮，亮处慢慢收，不压黑
        float3 x = c * lerp(1., 1.2, eye.w), y = x * (1 + x * .30) / (1 + x * .62);
        y = lerp((float3)dot(y, float3(.3, .6, .1)), y, 1.06);
        y *= 1. - .16 * smoothstep(.45, 1.05, length((v - .5) * float2(1.05, 1.1)));
        c = max(y, 0);
    } else {
    c = c * float3(.995, 1.01, 1.0);
    c = lerp((float3)dot(c, float3(.3, .6, .1)), c, .98);
    c = c / (1. + max(c - .75, 0.) * .55);
    c = pow(max(c, 0.), 1.12);
    c *= 1. - .34 * smoothstep(.45, 1.05, length((v - .5) * float2(1.05, 1.1)));
    }
#ifdef WHY
    }
#endif
    c = lerp(1.055 * pow(max(c, 1e-6), 1. / 2.4) - .055, c * 12.92, step(c, .0031308)); // 转成屏幕颜色，只在这里转一次
    return float4(c, 1.);
}
