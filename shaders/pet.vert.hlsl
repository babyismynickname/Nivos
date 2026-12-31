// 角色。LINE：外面那圈描边
#include "common.hlsli"
struct VIn { float3 pos : TEXCOORD0; float4 smooth_ : TEXCOORD1; float2 uv : TEXCOORD2; };
struct VOut { float2 uv : TEXCOORD0; float3 obj : TEXCOORD1; float3 nrm : TEXCOORD2; float3 wpos : TEXCOORD3; float4 pos : SV_Position; };
CB(Frame, 0, 1) { float4x4 viewProj; float4x4 view; float4x4 proj; float4 misc; };
CB(Obj, 1, 1) { float4x4 model; float4 line_; };
VOut main(VIn i) {
    VOut o;
    float br = sin(misc.x * 2.4) * .5 + .5;
    float3 p = i.pos;
    p.y *= 1. - br * .012;
    p.xz *= 1. + br * .012;
    o.uv = i.uv;
    o.obj = i.pos;
    // 法线往整颗圆团子的方向靠，小起伏不出碎阴影
    float3 ball = normalize((i.pos - float3(0., .42, 0.)) * float3(.8, 1.15, .8));
    o.nrm = normalize(mul((float3x3)model, normalize(lerp(i.smooth_.xyz, ball, .45))));
    o.wpos = mul(model, float4(p, 1)).xyz;
#ifdef LINE
    float mouth = 1. - 1.6 * step(.5, i.pos.z) * step(abs(i.pos.x), .13) * step(.32, i.pos.y) * step(i.pos.y, .48);
    float4 mv = mul(view, mul(model, float4(p + i.smooth_.xyz * line_.x * mouth, 1)));
    mv.xyz *= 1. + .028 / length(mv.xyz);
    o.pos = mul(proj, mv);
#else
    o.pos = mul(viewProj, float4(o.wpos, 1));
#endif
    return o;
}
