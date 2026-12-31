#pragma once
// 场景包：一个文件装下整个场景的网格、贴图、材质、能走和不能走的范围
#include "vec.h"
#include <SDL3/SDL.h>
#include <string>
#include <vector>

struct Vertex { float pos[3]; Sint16 nrm[4]; float uv[2]; Uint16 col[4]; }; // 颜色是半精度，第 4 个是摆动量
static_assert(sizeof(Vertex) == 36);
struct Instance { float row[3][4]; float col[4]; };

enum Attach { STATIC, SPIN, DROPS = 6 }; // 挂在什么上面：不动、跟着转轴转、喷出来的水珠
enum DrawFlag { CAST = 1, RECEIVE = 2, CARDS = 4 };

struct SceneTexture { int w, h, repeat, nearest; const Uint8 *png; int size; };
struct Material { int tex, lit, side, transparent, cut, anim; V4 color, emissive /* w：扣像素的界线 */, uv /* 缩放 xy 偏移 zw */; };
struct Draw { int mat, attach, flags; Uint32 firstIndex, indexCount, firstInstance, instanceCount; int vertexOffset; V3 center; float radius; };
struct Rect { float x0, x1, z0, z1; };
struct Bit { float x, y, z, k, gold; V3 col; };
struct Origin { int draw, first; std::string who, code; }; // 第 draw 块网格从第 first 个三角形起，是谁做的、那里的一小段代码

struct Scene {
    std::vector<Uint8> file;
    std::vector<SceneTexture> textures;
    std::vector<Material> materials;
    std::vector<Draw> draws;
    std::vector<Vertex> verts;
    std::vector<Uint32> indices;
    std::vector<Instance> instances; // 第 0 个是「不动」
    std::vector<Rect> solid, walk;   // 走不进去的、能走的
    std::vector<Bit> bits;           // 飘在空中的小片
    V3 spin;                         // 转轴在哪
    float sprayX, sprayZ;            // 水珠从哪喷出来
    float extra;                     // 场景包附带的一个数，引擎不用，留给游戏

    // 跑自检时才读，可以没有：场景包旁边、名字后面再加 .txt 的那个文件。引擎不管里面写的什么，原样给 pick 和 find 用
    std::vector<Origin> origins;
    std::string originsWhy;          // 没读进来的原因
    const Origin *originOf(int draw, int triangle) const; // 没有就回空的

    void load(const std::string &path);
    // 从 from 朝 dir 看过去，第一个碰到的地面、墙或屋顶。材质标了「可切」的墙，高过 cut 的部分已经切掉，不算
    bool hit(V3 from, V3 dir, float cut, V3 &at) const;

private:
    void loadOrigins(const std::string &path);
};

std::vector<Uint8> readFile(const std::string &path);
[[noreturn]] void fail(const std::string &why);
extern bool headless;        // 跑自检时为真：出错只打字，不弹窗
extern std::string appName;  // 出错弹窗的标题里用
std::string asset(const std::string &name); // assets 文件夹里的文件
