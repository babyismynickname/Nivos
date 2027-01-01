// 场景里所有东西的顶点着色器。SHADOW：画影子图；WHO：查画面用，多交一个「第几处」
#include "common.hlsli"

struct VIn {
    float3 pos : TEXCOORD0;
    float4 nrm : TEXCOORD1;
    float2 uv : TEXCOORD2;
    float4 col : TEXCOORD3; // rgb 颜色，a 摆动量
    float4 m0 : TEXCOORD4; // 每个实例的位置矩阵（三行）和颜色
    float4 m1 : TEXCOORD5;
    float4 m2 : TEXCOORD6;
    float4 icol : TEXCOORD7;
#ifdef WHO
    uint copy : SV_InstanceID;
#endif
};
struct VOut {
    float2 uv : TEXCOORD0;
    float3 nrm : TEXCOORD1;
    float3 wpos : TEXCOORD2;
    float3 col : TEXCOORD3;
    float3 shadow : TEXCOORD4;
#ifdef WHO
    nointerpolation float copy : TEXCOORD5;
#endif
    precise float4 pos : SV_Position; // 先画深浅、再画颜色，两趟算出来要一模一样
};

CB(Frame, 0, 1) {
    float4x4 viewProj;
    float4x4 shadowMat;
    float4 misc; // x 时间
};
CB(Obj, 1, 1) {
    float4x4 model;
    float4 uvT;  // 贴图缩放 xy、偏移 zw
};

VOut main(VIn i) {
    VOut o;
    float T = misc.x;
    float3 p = i.pos, n = i.nrm.xyz;
#ifndef SHADOW
    if (i.col.a != 0) { // 草、花、叶子随风摆
        float2 q = p.xz + float2(i.m0.w, i.m2.w); // 摆很多处的，各处按自己的位置摆
        float s = sin(T * 1.7 + q.x * .9 + q.y * .7) + .5 * sin(T * 3.1 + q.x * 2.3);
        p.x += s * i.col.a * .05;
        p.y += s * i.col.a * .012;
    }
#endif
    float3x3 im = float3x3(i.m0.xyz, i.m1.xyz, i.m2.xyz);
    float3 w = mul(im, p) + float3(i.m0.w, i.m1.w, i.m2.w);
    float3 len2 = im[0] * im[0] + im[1] * im[1] + im[2] * im[2]; // 每一列的长度平方
    float3 wn = mul(im, n / len2);
    w = mul(model, float4(w, 1)).xyz;
    wn = mul((float3x3)model, wn);
    o.col = i.col.rgb * i.icol.rgb;
    wn = normalize(wn);
    o.wpos = w;
    o.nrm = wn;
    o.uv = i.uv * uvT.xy + uvT.zw;
    o.shadow = mul(shadowMat, float4(w + wn * .035, 1)).xyz;
    o.pos = mul(viewProj, float4(w, 1));
#ifdef WHO
    o.copy = i.copy;
#endif
    return o;
}
