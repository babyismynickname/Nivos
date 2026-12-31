#pragma once
// 场景包：一个文件装下整个场景的网格、贴图、材质、能走和不能走的范围
#include "vec.h"
#include <SDL3/SDL.h>
#include <map>
#include <string>
#include <tuple>
#include <vector>

struct Vertex { float pos[3]; Sint16 nrm[4]; float uv[2]; Uint16 col[4]; }; // 颜色是半精度，第 4 个是摆动量
static_assert(sizeof(Vertex) == 36);
struct Instance { float row[3][4]; float col[4]; };

enum Attach { STATIC, SPIN, DROPS = 6 }; // 挂在什么上面：不动、跟着转轴转、喷出来的水珠
enum DrawFlag { CAST = 1, RECEIVE = 2, CARDS = 4 };

struct SceneTexture { int w, h, repeat, nearest; const Uint8 *png; int size; SDL_Surface *img = nullptr; }; // img：临时放进来的模型的贴图，没有 png
struct Material { int tex, lit, side, transparent, cut, anim; V4 color, emissive /* w：扣像素的界线 */, uv /* 缩放 xy 偏移 zw */; };
struct Draw { int mat, attach, flags; Uint32 firstIndex, indexCount, firstInstance, instanceCount; int vertexOffset; V3 center; float radius; };
struct Rect { float x0, x1, z0, z1; };
struct Bit { float x, y, z, k, gold; V3 col; };
struct Origin { int draw, first; std::string who, code; }; // 第 draw 块网格从第 first 个三角形起，是谁做的、那里的一小段代码

// 一条来源画的一件。同一块网格摆了很多处的，一处算一件
struct Part {
    int draw, copy;     // 第几块网格的第几处；只摆一处的，copy 是 0
    Uint32 from, to;    // 用了 indices 里的哪一段
    bool gone;          // 被 hide 藏掉了，方框还是藏之前的
    V3 lo, hi;          // 在场景里占的方框
    const Origin *by;   // 谁做的
    V3 mid() const { return (lo + hi) * .5f; }
};
// 几件合成的一样东西：同一串来源、挨在一起、大小不超过 8 米。来源里用「 ← 」隔开的，当作从里到外谁调用谁
struct Thing { std::string name; std::vector<int> parts; V3 lo{1e9f, 1e9f, 1e9f}, hi{-1e9f, -1e9f, -1e9f}; };
// 脚本里指东西的写法：来源里的文字，后面可以加「@ x z 米」，只要整件都在这个圈里的。文字写 * 是圈里的全部
struct Target { std::string word; bool ring = false; float x = 0, z = 0, r = 0; };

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

    // 下面几个在 parts.cpp。算一次就留着，改了场景要调 changed()
    const std::vector<Part> &parts() const;
    const std::vector<Thing> &things() const;
    V3 corner(const Part &p, Uint32 k) const; // indices 第 k 个那一角在场景里的位置；会转的没算转轴
    int partAt(int draw, int triangle, int copy) const;      // 是 parts() 里的第几件，没有来源就回 -1
    int thingOf(int part) const { things(); return owner_[part]; }
    // 按 t 找出是哪几件。partly：文字对得上、但只有一部分在圈里的有几件；why 不空就是没找到的原因
    std::vector<int> choose(const Target &t, int &partly, std::string &why) const;
    void changed(); // 场景改过了。list 打出来的写法记着，改过以后还是指原来那几件
    std::map<std::tuple<int, Uint32, int>, std::pair<V3, V3>> hidden; // hide 藏掉的：第几块网格、从 indices 第几个起、第几处 → 藏之前占的方框

    void load(const std::string &path);
    // 从 from 朝 dir 看过去，第一个碰到的地面、墙或屋顶。材质标了「可切」的墙，高过 cut 的部分已经切掉，不算
    bool hit(V3 from, V3 dir, float cut, V3 &at) const;

private:
    void loadOrigins(const std::string &path);
    mutable std::vector<Part> parts_;
    mutable std::vector<int> first_, owner_; // 每块网格的第一件在哪；每件属于哪样东西
    mutable std::vector<Thing> things_;
    struct Row { std::string name, who; float x, z, r; std::vector<std::tuple<int, Uint32, int>> parts; };
    std::vector<Row> said_; // 改之前的每样东西：打出来是什么样、是哪几件（写法和 hidden 一样）
};

std::string brief(std::string who); // 来源只留最里面三层，打字用
std::string name(const std::string &who, V3 lo, V3 hi); // 写成能直接粘进 hide、move、see 的样子：来源 @ x z 米。Scene::choose 认得，只会选中这一样
std::vector<Uint8> readFile(const std::string &path);
[[noreturn]] void fail(const std::string &why);
extern bool headless;        // 跑自检时为真：出错只打字，不弹窗
extern int scriptRow;        // 自检脚本跑到第几行，出错、崩溃时报出来；没在跑脚本是 0
extern std::string appName;  // 出错弹窗的标题里用
std::string asset(const std::string &name); // assets 文件夹里的文件
