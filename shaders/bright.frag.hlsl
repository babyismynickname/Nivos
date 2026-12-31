#include "post.hlsli"
float4 main(float2 v : TEXCOORD0) : SV_Target {
    float3 c = 0;
    for (int x = -1; x <= 1; x++) for (int y = -1; y <= 1; y++) c += max(at(v + float2(x, y) * 1.5 * unit / low).rgb - float3(1.0, .80, .70), 0.);
    return float4(c / 9., 1.);
}
