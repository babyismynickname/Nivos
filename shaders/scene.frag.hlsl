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
TEX(2, shadowDep) // 同一张影子图，直接读深浅
TEX3(3, giR)      // 提前算好的反弹光
TEX3(4, giG)
TEX3(5, giB)
TEX(6, mirrorMap) // 水面的倒影

CB(Frame, 0, 3) {
    float4 sunDir, sunCol, fillDir, fillCol, skyCol, groundCol;
    float4 firePos[5]; // w 照多远
    float4 fireCol[5];
    float4 misc; // x 画面高（格），y 切面高度，z 只算到第几步
    float4 eye;   // w 光有多像真的，0 是二分阴影
    float4 giLo, giDim; // 反弹光从哪开始、几米一个点；各方向几个点，w 有没有
    float4 knobs; // 反弹光、影子多软、反光、透光
    float4 sunR, sunU; // 影子图的横竖方向；w 每米占几成
    float4 water;      // x 有倒影的水面多高，y 有没有
    float4x4 mirrorMat;
};
CB(Mat, 1, 3) {
    float4 color;
    float4 emissive; // w 扣像素的界线
    float4 flags, more; // more：x 是水面。flags：x 接影子，y 两面用同一个法线（树叶），z 双面，w 要切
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

static const float NEAR = 10, WIDE = 16; // 各查几个点。四个相邻的点各转一个角度，缩小以后等于四倍
// 软影子：离挡光的东西越远越糊。先在附近找挡着的有多远，再按这个远近决定糊多宽
float softShadow(float3 c, float3 n, float2 frag) {
    if (c.x < 0 || c.x > 1 || c.y < 0 || c.y > 1 || c.z > 1) return 1;
    float phi = quad(frag) * 6.283185307179586;
    float2 slope = float2(dot(n, sunR.xyz), dot(n, sunU.xyz)) / max(dot(n, sunDir.xyz), .25) * .01, m = float2(sunR.w, sunU.w);
    float wide = .045 * knobs.y, find = clamp(wide * 5, .02, .5), sum = 0, hit = 0;
    for (int i = 0; i < NEAR; i++) {
        float r = sqrt((i + .5) / NEAR) * find, t = i * 2.399963229728653 + phi;
        float2 o = float2(cos(t), sin(t)) * r, q = c.xy + o * m;
        float d = shadowDep.SampleLevel(s_shadowDep, float2(q.x, 1 - q.y), 0).r;
        if (d < c.z + dot(slope, o) - .0006) { sum += d; hit++; }
    }
    if (hit < .5) return 1;
    if (hit > NEAR - .5) return 0; // 附近全挡着，不用细算
    float r1 = clamp((c.z - sum / hit) * 100 * wide, .012, find), s = 0;
    for (int j = 0; j < WIDE; j++) {
        float r = sqrt((j + .5) / WIDE) * r1, t = j * 2.399963229728653 + phi + 1;
        float2 o = float2(cos(t), sin(t)) * r, q = c.xy + o * m;
        s += shadowMap.SampleCmpLevelZero(s_shadowMap, float2(q.x, 1 - q.y), c.z + dot(slope, o) - .0005).r;
    }
    return s / WIDE;
}

// 二分阴影：太阳照到、照不到只有两档，交界是一条干净的边
float hard(float x, float at) { float w = max(fwidth(x), .002) * .75; return smoothstep(at - w, at + w, x); }
#ifdef WHY
static float sunny; // 太阳照到几成
#define FROM(k) if (misc.z >= k)
#else
#define FROM(k)
#endif
static const float SUNK = 1.05; // 和 render.rs 的 SUN 一样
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

// 像真的光：连续的明暗、软影子、反弹光、反光、草叶透光。k 是掺几成，剩下的还是二分阴影
float3 realLight(float3 n, PIn i, float2 frag, float3 albedo) {
    float k = eye.w;
    float3 v = normalize(eye.xyz - i.wpos), l = sunDir.xyz;
    bool leaf = flags.y > .5, water_ = more.x > .5;
    float3 flatN = n;
    if (water_) n = ripple(i.wpos.xz, fillDir.w);
    float d = dot(n, l), sh = 1;
    FROM(5) if (flags.x > .5 && (d > 0 || leaf)) sh = softShadow(i.shadow, flatN, frag);
    float day = lerp(hard(d, .12) * (n.y > .4 ? .97 : .83), leaf ? saturate(d * .7 + .3) : saturate(d), k) * SUNK;
    float3 sun = sunCol.rgb * sh * day;
    // 从四面八方来的光
    float3 plain = lerp(groundCol.rgb, skyCol.rgb, n.y > .4 ? .92 : n.y > -.3 ? .62 : .3) * 1.06 + fillCol.rgb * .22, around = plain;
    if (giDim.w > .5) {
        float3 p = (i.wpos + flatN * giLo.w * .6 - giLo.xyz) / giLo.w, e = min(p, giDim.xyz - 1 - p);
        float in_ = saturate(min(min(e.x, e.z) / 4, 1)) * step(p.y, giDim.y);
        if (in_ > 0) {
            float3 q = (p + .5) / giDim.xyz;
            float4 r = giR.SampleLevel(s_giR, q, 0), g = giG.SampleLevel(s_giG, q, 0), b = giB.SampleLevel(s_giB, q, 0);
            float3 mid = float3(r.x, g.x, b.x), e3 = max(mid + float3(dot(r.yzw, n), dot(g.yzw, n), dot(b.yzw, n)), mid * .15);
            e3 = lerp((float3)dot(e3, float3(.3, .6, .1)) * float3(.97, 1, 1.05), e3, .7) * 1.12; // 弹过来的颜色太浓，整面墙会发黄
            around = lerp(plain, e3 * knobs.x, in_);
        }
    }
    float3 L = sun + lerp(plain, around, k);
    if (leaf) L += sunCol.rgb * sh * knobs.w * k * .34 * float3(1.05, 1.1, .55);
    FROM(6) for (int j = 0; j < 5; j++) {
        float3 to = firePos[j].xyz - i.wpos;
        float m = length(to), c = firePos[j].w;
        if (m < c) { float a = saturate(1 - pow(m / c, 4)); L += saturate(dot(n, to / m) * .8 + .2) * fireCol[j].rgb * a * a / max(pow(m, 1.6), .25); }
    }
#ifdef WHY
    sunny = sh * saturate(d);
#endif
    // 反光：表面平滑的地方映出太阳
    float3 h = normalize(v + l);
    float rough = water_ ? .16 : leaf ? .62 : .5, a2 = pow(rough, 4), nh = saturate(dot(n, h)), nv = saturate(dot(n, v)) + .05, nl = saturate(d);
    float q = nh * nh * (a2 - 1) + 1, D = a2 / (PI * q * q), F = .04 + .96 * pow(1 - saturate(dot(v, h)), 5), G = .25 / lerp(nv * nl, 1, rough * .5);
    float3 spec = sunCol.rgb * sh * nl * min(D * F * G, 6) * knobs.z * k * (water_ ? .8 : 1.);
    float3 o = L / PI * albedo + spec;
    if (water_) { // 倒影：波纹把它推歪一点；越斜着看越像镜子
        float3 sky = float3(.62, .74, .86), got = sky;
        if (water.y > .5 && abs(i.wpos.y - water.x) < .06) {
            float4 q = mul(mirrorMat, float4(i.wpos, 1));
            float2 uv = q.xy / q.w + n.xz * float2(.10, .16);
            got = mirrorMap.SampleLevel(s_mirrorMap, float2(uv.x, 1 - uv.y), 0).rgb;
        }
        o = lerp(o, got, saturate((.24 + .76 * pow(1 - saturate(dot(n, v)), 3)) * knobs.z * k));
    }
    return o;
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
#if defined(REAL) || defined(WHY)
    [branch] if (eye.w > 0) {
        float3 o = realLight(n, i, frag, c.rgb) + emissive.rgb;
#ifdef WHY
        return float4(o, sunny);
#else
        return float4(o, color.a < 1 ? c.a : 1);
#endif
    }
#endif
#ifdef WHY // 4 光，不算影子，5 影子，6 灯火和自己发的光
    c.rgb = light(n, i, frag) * c.rgb;
    return float4(c.rgb + (misc.z < 6 ? 0 : emissive.rgb), sunny);
#else
    return float4(light(n, i, frag) * c.rgb + emissive.rgb, color.a < 1 ? c.a : 1);
#endif
#endif
}
