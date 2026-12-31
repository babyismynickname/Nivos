// PET：角色的描边。
// 查画面上是什么：不算光，每一点记下是第几块网格、什么颜色、贴图上的哪里、场景里的哪里
#include "common.hlsli"

#ifdef PET
struct PIn { float2 uv : TEXCOORD0; float3 vObj : TEXCOORD1; float3 vN : TEXCOORD2; float3 vW : TEXCOORD3; };
#else
struct PIn {
    float2 uv : TEXCOORD0;
    float3 nrm : TEXCOORD1;
    float3 wpos : TEXCOORD2;
    float3 col : TEXCOORD3;
    float3 shadow : TEXCOORD4;
    nointerpolation float copy : TEXCOORD5;
    uint tri : SV_PrimitiveID;
};
#endif
struct POut { float4 what : SV_Target0; float4 at : SV_Target1; float4 size : SV_Target2; };

#ifdef PET
POut main(PIn i) { POut o; o.what = float4(-2, 0, 0, 0); o.at = float4(i.vW, 1); o.size = 0; return o; }
#else
TEX(0, map)
CB(Pick, 0, 3) {
    float4 color;
    float4 info; // x 第几块，y 扣像素的界线，z 切面高度
};

POut main(PIn i) {
    float4 c = map.Sample(s_map, i.uv) * color;
    if (c.a < info.y || i.wpos.y > info.z) discard;
    float3 s = saturate(c.rgb * i.col);
    s = floor(lerp(1.055 * pow(max(s, 1e-6), 1. / 2.4) - .055, s * 12.92, step(s, .0031308)) * 255 + .5);
    POut o;
    o.what = float4(info.x, s.r * 65536 + s.g * 256 + s.b, i.uv);
    o.at = float4(i.wpos, 1);
    // 贴图横着、竖着走一整张，在场景里是几米。ddx、ddy 不会跨到旁边的面上去
    float2 a = ddx(i.uv), b = ddy(i.uv);
    float3 p = ddx(i.wpos), r = ddy(i.wpos);
    float det = a.x * b.y - a.y * b.x;
    o.size = det == 0 ? 0 : float4(length(p * b.y - r * a.y), length(r * a.x - p * b.x), 0, 0) / abs(det);
    o.size.zw = float2(i.tri, i.copy);
    return o;
}
#endif
