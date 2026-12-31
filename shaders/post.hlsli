#include "common.hlsli"
TEX(0, map)
TEX(1, dep)
CB(Post, 0, 3) {
    float4 size;     // 场景画布宽高 xy，窗口宽高 zw
    float4 par;      // comp、fin：x 镜头拉远程度，y 对焦距离，z 几个点算一格；blur：xy 方向
    float4 sun;
};
#define low size.xy
#define res size.zw
#define wide par.x
#define unit par.z      // 几个点算一格
// 画布从左上角算起，v 从左下角算起，只在取样时翻一下
float4 at(float2 p) { return map.SampleLevel(s_map, float2(p.x, 1 - p.y), 0); }
float Z(float2 p) { return 100. / (200.5 - (dep.SampleLevel(s_dep, float2(p.x, 1 - p.y), 0).x * 2. - 1.) * 199.5) * 2.; }
