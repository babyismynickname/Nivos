// 场景的像素着色器，二分阴影。
// CUT：要扣掉像素的（树叶、网、城墙切面）；UNLIT：自己发光的；WHY：给 why 用，只算到第 misc.z 步
#include "common.hlsli"

struct PIn {
    float2 uv : TEXCOORD0;
    float3 nrm : TEXCOORD1;
    float3 wpos : TEXCOORD2;
    float3 col : TEXCOORD3;
    float3 shadow : TEXCOORD4;
    float4 pos : SV_Position;
    bool front : SV_IsFrontFace;
};

TEX(0, map)
TEXCMP(1, shadowMap)

CB(Frame, 0, 3) {
    float4 sunDir, sunCol, fillDir, fillCol, skyCol, groundCol;
    float4 firePos[5]; // w 照多远
    float4 fireCol[5];
    float4 misc; // x 画面高（格），y 切面高度，z 只算到第几步
};
CB(Mat, 1, 3) {
    float4 color;
    float4 emissive; // w 扣像素的界线
    float4 flags;    // x 接影子，y 两面用同一个法线（树叶），z 双面，w 要切
};

float shadowAt(float3 c, float2 frag) {
    c.z -= .0006;
    if (c.x < 0 || c.x > 1 || c.y < 0 || c.y > 1 || c.z > 1) return 1;
    float phi = frac(52.9829189 * frac(dot(frag, float2(.06711056, .00583715)))) * 6.283185307179586, s = 0;
    for (int i = 0; i < 5; i++) {
        float r = sqrt((i + .5) / 5.), t = i * 2.399963229728653 + phi;
        float2 q = c.xy + float2(cos(t), sin(t)) * r / 4096.;
        s += shadowMap.SampleCmpLevelZero(s_shadowMap, float2(q.x, 1 - q.y), c.z).r;
    }
    return s * .2;
}

// 二分阴影：太阳照到、照不到只有两档，交界是一条干净的边
float hard(float x, float at) { float w = max(fwidth(x), .002) * .75; return smoothstep(at - w, at + w, x); }
#ifdef WHY
static float sunny; // 太阳照到几成
#define FROM(k) if (misc.z >= k)
#else
#define FROM(k)
#endif
float3 light(float3 n, PIn i, float2 frag) {
    float lit = hard(dot(n, sunDir.xyz), .12);
    FROM(5) lit *= flags.x > .5 ? smoothstep(.35, .65, shadowAt(i.shadow, frag)) : 1;
    // 亮面都给一样的光，只按朝上朝侧分一点点，免得屋顶和地面糊成一片
    float3 L = lerp(groundCol.rgb, skyCol.rgb, n.y > .4 ? .92 : n.y > -.3 ? .62 : .3) * 1.06 + fillCol.rgb * .22;
    L += lit * sunCol.rgb * (n.y > .4 ? .70 : .60);
    FROM(6) for (int k = 0; k < 5; k++) { // 灯火是软的，只有太阳分两档
        float3 v = firePos[k].xyz - i.wpos;
        float d = length(v), c = firePos[k].w;
        if (d < c) { float a = saturate(1 - pow(d / c, 4)); L += saturate(dot(n, v / d) * .8 + .2) * fireCol[k].rgb * a * a / max(pow(d, 1.6), .25); }
    }
#ifdef WHY
    sunny = lit;
#endif
    return L / PI;
}

float4 main(PIn i) : SV_Target {
    float4 c = map.Sample(s_map, i.uv) * color;
    c.rgb *= i.col;
#if defined(CUT) || defined(UNLIT)
    if (c.a < emissive.w || (flags.w > .5 && i.wpos.y > misc.y)) discard;
#endif
#ifdef WHY // 1 贴图，2 乘上材质的颜色，3 乘上顶点的颜色
    if (misc.z < 3) c.rgb = map.Sample(s_map, i.uv).rgb * (misc.z < 2 ? 1 : color.rgb);
    if (misc.z < 4) return float4(c.rgb, 1);
#endif
#ifdef UNLIT
    return c;
#else
    float2 frag = float2(i.pos.x, misc.x - i.pos.y);
    float3 n = normalize(i.nrm);
    if (flags.y < .5 && flags.z > .5 && !i.front) n = -n;
#ifdef WHY // 4 光，不算影子，5 影子，6 灯火和自己发的光
    c.rgb = light(n, i, frag) * c.rgb;
    return float4(c.rgb + (misc.z < 6 ? 0 : emissive.rgb), sunny);
#else
    return float4(light(n, i, frag) * c.rgb + emissive.rgb, color.a < 1 ? c.a : 1);
#endif
#endif
}
