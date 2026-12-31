#pragma once
// 读 glb、gltf 模型，变成和场景包一样的顶点、材质、贴图。带骨骼的摆成没有动作时的样子，动作不读
#include "scene.h"

struct Model {
    struct Piece { Uint32 first, count; int mat; };
    std::vector<Vertex> verts;
    std::vector<Uint32> indices;
    std::vector<Piece> pieces;        // 一种材质一块
    std::vector<Material> materials;  // tex 是 images 里的第几张
    std::vector<SceneTexture> images; // 图在 img 里，和场景包一样从最下面一行开始存
    V3 lo, hi;                        // 占的方框
    std::string note;                 // 有什么没照原样来，「；」开头
};
std::string loadModel(const std::string &path, Model &to); // 回空的是读好了，否则是哪里不对