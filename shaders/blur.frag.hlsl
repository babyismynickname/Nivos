#include "post.hlsli"
float4 main(float2 v : TEXCOORD0) : SV_Target {
    float3 c = 0;
    float w = 0;
    for (int i = -9; i <= 9; i++) { float k = exp(-float(i * i) / 32.); c += at(v + par.xy * i).rgb * k; w += k; }
    return float4(c / w, 1.);
}
