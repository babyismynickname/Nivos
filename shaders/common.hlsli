// 所有着色器共用。贴图和取样器成对绑定：D3D12 用 register，Vulkan（以后上安卓）用 vk::binding
#ifdef __spirv__
#define TEX(n, T) [[vk::combinedImageSampler]][[vk::binding(n, 2)]] Texture2D<float4> T; [[vk::combinedImageSampler]][[vk::binding(n, 2)]] SamplerState s_##T;
#define TEXCMP(n, T) [[vk::combinedImageSampler]][[vk::binding(n, 2)]] Texture2D<float4> T; [[vk::combinedImageSampler]][[vk::binding(n, 2)]] SamplerComparisonState s_##T;
#define CB(name, n, sp) [[vk::binding(n, sp)]] cbuffer name
#else
#define TEX(n, T) Texture2D<float4> T : register(t##n, space2); SamplerState s_##T : register(s##n, space2);
#define TEXCMP(n, T) Texture2D<float4> T : register(t##n, space2); SamplerComparisonState s_##T : register(s##n, space2);
#define CB(name, n, sp) cbuffer name : register(b##n, space##sp)
#endif

#ifdef __spirv__
#define TEX3(n, T) [[vk::combinedImageSampler]][[vk::binding(n, 2)]] Texture3D<float4> T; [[vk::combinedImageSampler]][[vk::binding(n, 2)]] SamplerState s_##T;
#else
#define TEX3(n, T) Texture3D<float4> T : register(t##n, space2); SamplerState s_##T : register(s##n, space2);
#endif
// 相邻 2x2 个点各转一个角度撒点。画布比窗口大一倍，缩回去时四个点正好匀掉，看不到花纹
float quad(float2 frag) { uint2 p = uint2(frag) & 1; return (p.x + p.y * 2 + .5) * .25; }
// 水面的小波纹，朝上的法线
float3 ripple(float2 p, float t) {
    float2 g = 0;
    float a = .3, f = 2.1, k = .030;
    for (int i = 0; i < 6; i++) { float2 d = float2(cos(a), sin(a)); g += d * cos(dot(p, d) * f + t * (1.1 + i * .35)) * k; a += 2.2; f *= 1.55; k *= .86; }
    return normalize(float3(-g.x, 1, -g.y));
}

static const float PI = 3.14159265358979;
