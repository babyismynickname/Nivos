#include "common.hlsli"
struct PIn { float2 uv : TEXCOORD0; float3 vObj : TEXCOORD1; float3 vN : TEXCOORD2; float3 vW : TEXCOORD3; };
#ifdef LINE
float4 main(PIn i) : SV_Target { return float4(.095, .038, .026, 1.); }
#else
TEX(0, map)
CB(Pet, 0, 3) { float4 body, cheek, cream, blush, dark, foot, eyePos; };
float disc(float2 p) { float d = length(p), f = max(fwidth(d), .002); return 1. - smoothstep(1. - f, 1. + f, d); }
float w(float3 t, float3 r) { float3 d = t - r; return exp(-dot(d, d) * 160.); }
float4 main(PIn i) : SV_Target {
    float3 vObj = i.vObj, vN = i.vN;
    float3 t = pow(max(map.Sample(s_map, i.uv).rgb, 0.), 1. / 2.2);
    float front = step(0., vObj.z), facing = smoothstep(.25, .45, dot(normalize(vN), normalize(eyePos.xyz - i.vW)));
    // 贴图只用来分辨部位，颜色一律换成定稿的几种
    const float3 rb = float3(.74, .50, .31);
    float low = 1. - smoothstep(.15, .19, vObj.y), ear = smoothstep(.74, .78, vObj.y) * smoothstep(.20, .26, abs(vObj.x)) * step(vObj.z, .25);
    float mouth = front * facing * step(abs(vObj.x), .11) * step(.33, vObj.y) * step(vObj.y, .47);
    float a = w(t, rb) + w(t, rb * .8) + 1e-5, b = w(t, float3(.93, .70, .47)), c = w(t, float3(.96, .91, .79)), d = w(t, float3(.93, .58, .48)), e = (w(t, float3(.10, .06, .05)) + w(t, float3(.25, .14, .09)) * 1.2), f = w(t, float3(.89, .62, .61)) * low;
    b += d * (1. - ear) * (1. - low) * step(vObj.y, .6); b *= step(vObj.y, .64); f += d * ear; e *= mouth;
    float3 alb = (body.rgb * a + cheek.rgb * b + cream.rgb * c + dark.rgb * e + foot.rgb * f) / (a + b + c + e + f);
    // 眼睛和腮红按位置画
    float2 E = float2(.212, .512), Es = float2(.080, .098), C = float2(.385, .424), Cs = float2(.078, .048);
    float2 q = float2(abs(vObj.x), vObj.y), k = q - E;
    float s = sign(vObj.x);
    alb = lerp(alb, blush.rgb, front * disc((q - C) / Cs));
    alb = lerp(alb, body.rgb, front * disc(k / float2(Es.x * 1.15, Es.y * 1.12)));
    k /= Es;
    float eye = front * disc(k);
    alb = lerp(alb, lerp(float3(.20, .075, .045), dark.rgb * .6, smoothstep(-.87, .0, k.y)), eye);
    float2 h = float2(k.x * s, k.y);
    float hl = eye * max(disc((h - float2(-.30, .41)) / float2(.34, .33)), disc((h - float2(.325, -.47)) / float2(.15, .13)));
    alb = lerp(alb, (float3)1.08, hl);
    float3 N = normalize(vN);
    float3 col = alb * lerp(float3(.95, .87, .85), (float3)1.14, step(.15, vObj.y + .08 * N.x));
    col = pow(max(col, 0.), 1.4) * (float3(.70, .60, .56) + float3(.62, .46, .26) * max(dot(N, normalize(float3(-9.5, 8.2, -5.2))), 0.) + .10 * max(N.y, 0.));
    return float4(col, 1.);
}
#endif
