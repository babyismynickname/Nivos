#include "common.hlsli"
#ifdef CUT
TEX(0, map)
CB(Mat, 0, 3) { float4 cut; };
void main(float2 uv : TEXCOORD0) { if (map.Sample(s_map, uv).a < cut.x) discard; }
#else
void main() {}
#endif
