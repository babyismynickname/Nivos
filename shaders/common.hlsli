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

static const float PI = 3.14159265358979;
