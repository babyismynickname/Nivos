struct VOut { float2 v : TEXCOORD0; float4 pos : SV_Position; };
// 铺满画面的一个三角形。v 从左下角算起，和网页版一致
VOut main(uint id : SV_VertexID) { VOut o; o.v = float2((id << 1) & 2, id & 2); o.pos = float4(o.v * 2 - 1, 0, 1); return o; }
