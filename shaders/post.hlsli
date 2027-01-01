#include "common.hlsli"
TEX(0, map)
TEX(1, dep)
CB(Post, 0, 3) {
    float4 size;     // 场景画布宽高 xy，窗口宽高 zw
    float4 par;      // comp、fin：x 镜头拉远程度，y 对焦距离，z 几个点算一格；blur：xy 方向
    float4 sun;
    float4 eye;      // 镜头在哪；w 光有多像真的
    float4 camR, camU, camF; // 镜头的右、上、前；w 横竖各能看多宽、时间
    float4 sky, knobs;
};
#define low size.xy
#define res size.zw
#define wide par.x
#define unit par.z      // 几个点算一格
// 画布从左上角算起，v 从左下角算起，只在取样时翻一下
float4 at(float2 p) { return map.SampleLevel(s_map, float2(p.x, 1 - p.y), 0); }
float Z(float2 p) { return 100. / (200.5 - (dep.SampleLevel(s_dep, float2(p.x, 1 - p.y), 0).x * 2. - 1.) * 199.5) * 2.; }
// 画面上这一点在场景里的哪里，和反过来
float3 place(float2 p, float d) { return eye.xyz + d * (camF.xyz + camR.xyz * camR.w * (p.x * 2 - 1) + camU.xyz * camU.w * (p.y * 2 - 1)); }
float3 screen(float3 w) { float3 r = w - eye.xyz; float z = dot(r, camF.xyz); return float3(.5 + .5 * dot(r, camR.xyz) / (z * camR.w), .5 + .5 * dot(r, camU.xyz) / (z * camU.w), z); }
