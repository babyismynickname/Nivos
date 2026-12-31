#pragma once
// 画面：影子、场景、角色、后期。画什么由游戏每帧交来的 View 决定
#include "pics.h"
#include "scene.h"
#include <memory>

constexpr float FOV = 28 * PI / 180; // 镜头上下能看多宽

// 每帧画面要的东西，游戏填好交给 Renderer
struct View {
    double time = 0;
    V3 eye, target;        // 镜头在哪、对准哪
    V3 center;             // 飘的小片围着这一点循环出现
    V3 sunAt;              // 影子范围的中心
    float wide = 0;        // 镜头拉远了多少，0 到 1：影子范围和景深跟着变
    float focus = 0;       // 镜头到对准点的距离
    float cut = 24;        // 「可切」的墙切到多高
    V3 petPos;             // 角色在哪、朝哪
    float petYaw = 0;
    bool mark = false;     // 画不画落点
    V3 markAt;
    float markAge = 0;     // 落点出现了多久
};

// 角色：模型、贴图（assets 里的文件名）、站起来多高、各部位的颜色
struct Pet {
    std::string model, texture;
    float height = .43f;
    unsigned body = 0xffffff, cheek = 0xffffff, cream = 0xffffff, blush = 0xffffff, dark = 0x000000, foot = 0xffffff;
};

// 光的颜色和强弱。不改就是引擎自带的这一套；游戏可以在跑起来之前改，检查脚本里用 look 临时改
struct Look {
    struct Lamp { unsigned color; float power; };
    Lamp sun{0xffe6c8, 4.9f};    // 太阳，只加在亮面上
    Lamp sky{0xcdd4e0, 1.8f};    // 朝上的面主要看它，影子里的颜色也是
    Lamp ground{0x85847e, 1.8f}; // 朝侧、朝下的面掺得多
    Lamp fill{0xe2e2e8, 1.1f};   // 到处都加一点
};

// 一盏小灯。最多 5 盏
struct Light { V3 pos; float power, reach; unsigned color; bool flicker; };

struct Mesh { Uint32 first = 0, count = 0; int offset = 0; };

struct Stats { int draws = 0, shadowDraws = 0; float textureMB = 0; };

struct Renderer {
    SDL_GPUDevice *dev = nullptr;
    Stats stats;
    Look look;
    float petTall() const { return petLook.height; }

    void init(SDL_Window *win, Scene &scene, const Pet &pet, const std::vector<Light> &lights); // win 可以是空的：只截图。scene 要一直留着，脚本里的 hide、move、place 会临时改它
    void resize(int w, int h);
    // toFile：画到截图用的画布；ask：不空时再画一遍，记下每一点是什么（三张颜色、一张深度，给 pick 用）
    void frame(const View &v, SDL_GPUCommandBuffer *cmd, SDL_GPUTexture *out, bool toFile, SDL_GPUTexture *const *ask = nullptr);
    // 截图：path 存 png；raw 不空时，把后期之前、之后的场景画布也存下来，查问题用
    void shot(const View &v, const std::string &path, const std::string &raw);
    int w = 0, h = 0, lowW = 0, lowH = 0; // 窗口大小；场景画布大小
    float unit = 1;                        // 场景画布里几个点算一格（540 格高）

    // 美术用的，都在 art.cpp。打出结果；回空的是没问题，否则是哪里不对
    std::string pick(const View &v, float right, float down);  // 画面上这一点是什么
    std::string pickArea(const View &v, Area a);               // 这一块里都有哪些贴图，各占多少
    std::string saveTexture(int i, const std::string &path);   // 场景包里的第 i 张贴图存成 png
    std::string find(const Target &t) const;                   // 来源里有这几个字的东西都在哪
    std::string sharp(const std::vector<View> &views, size_t most); // 这些画面上，哪些贴图拉长了、太糊、太细
    std::string uses(int i) const;                             // 第 i 张贴图用在哪
    std::string uses(const Target &t) const;                   // 反过来：这样东西用了哪些贴图
    std::string why(const View &v, float u0, float v0, float u1, float v1); // 这一块的颜色是一步一步怎么来的；四个数里两个角一样就是一个点
    std::string swapTexture(int i, const std::string &path, float kx, float ky); // 换成别的图，kx、ky：横着竖着各多铺几遍

    // 看清场景里有什么、临时改场景，在 edit.cpp。改动只在这份脚本里有效
    std::string list(const View &v, Area a);                   // 这一块里都有哪些东西，各占多少
    std::string hide(const Target &t);
    std::string move(const Target &t, V3 by, float degrees);   // 挪开这么多米，绕着自己的中心转
    std::string place(const std::string &path, float x, float z, float tall, float degrees); // 放一个 glb 模型，缩放到 tall 米高
    Rect edited{}; // 上一次 hide、move 动的东西原来占的地方
    std::string undo();                                        // 上面三样改的全部还原
    // 这个镜头下 want 里的几件看得见多少
    struct Seen { int dots = 0; Area box{1, 1, 0, 0}; float hidden = 0; std::string who; }; // 几个点；框在哪；画面里的那部分被挡住几成，主要是谁挡的
    std::vector<V3> spread(const std::vector<int> &want) const; // 在它们表面上撒一把点，给 seen 算被挡住多少
    Seen seen(const View &v, const std::vector<int> &want, const std::vector<V3> &skin);
    const Scene &where() const { return *scene_; }

private:
    struct Tex { SDL_GPUTexture *t = nullptr; SDL_GPUSampler *s = nullptr; int w = 1, h = 1; float kx = 1, ky = 1; };
    struct Dot { float draw, color, u, v, x, y, z, w, mx, my, tri, copy; }; // 和 pick.frag 对应。draw：第几块网格，-1 是什么都没有，-2 是角色；mx、my：一整张贴图盖几米；tri、copy：这块网格的第几个三角形、第几处
    std::vector<Dot> ask(const View &v);
    size_t upload(SDL_GPUCommandBuffer *cmd, SDL_Surface *img, bool pixel, bool repeat, Tex &to); // 回占多少字节

    template <class F> void texels(const Part &p, F each) const; // 这一件的贴图铺得多密，一个三角形叫一次 each(面积, 横着每米几个点, 竖着每米几个点)
    std::vector<V4> stage(const View &v, int k, SDL_Rect r); // 画到第 k 步，读回这一块：每个点的红绿蓝（0 到 255，屏幕上的颜色）和太阳照到几成。k 是 0 就照常画，12 是照常画、读还没做后期的那张
    std::string around(const std::vector<int> &skip, V3 lo, V3 hi) const; // 这个框里还有哪些别的东西
    std::string kinds(const std::vector<int> &ids) const;
    float step_() const;
    void follow(const char *cmd, const std::vector<int> &ids, const std::string &beside, bool blocked);
    Mat proj() const; // 镜头的投影矩阵
    void remember(); // 第一次改之前留一份，给 undo 用
    struct Before { std::vector<Uint32> indices; std::vector<Instance> instances; std::vector<Draw> draws; size_t verts, origins, textures, materials; std::vector<Rect> solid; };
    std::unique_ptr<Before> before;
    bool stale = false; // 场景改过，下次画之前要重传

    Scene *scene_ = nullptr;
    Pet petLook;
    std::vector<Light> lights;
    std::vector<Tex> tex;
    Tex white, petTex;
    std::vector<int> order; // 按管线、贴图排好的绘制顺序
    SDL_GPUBuffer *vb = nullptr, *ib = nullptr, *inst = nullptr, *dyn = nullptr;
    SDL_GPUTransferBuffer *dynUp = nullptr;
    Mesh petMesh, quad, ring;
    float petSize = 1, petLow = 0;
    SDL_GPUGraphicsPipeline *scene[3][3] = {}, *glass[2] = {}, *shadow[2][3] = {}, *pet = nullptr, *petLine = nullptr, *what[3] = {};
    int step = 0; // why 用：只算到第几步，0 是照常画
    SDL_GPUGraphicsPipeline *sceneWhy[3][3] = {}, *compWhy = nullptr, *finWhy = nullptr, *whatLine = nullptr;
    SDL_GPUGraphicsPipeline *comp = nullptr, *bright = nullptr, *blur = nullptr, *finShot = nullptr, *finWin = nullptr;
    SDL_GPUSampler *sRepeat = nullptr, *sClamp = nullptr, *sPixel = nullptr, *sNearest = nullptr, *sLinear = nullptr, *sShadow = nullptr;
    SDL_GPUTexture *shadowMap = nullptr, *rt = nullptr, *depth = nullptr, *ao = nullptr, *half1 = nullptr, *half2 = nullptr;
    int halfW = 1, halfH = 1; // 泛光用的小画布
    SDL_GPUTextureFormat winFormat = SDL_GPU_TEXTUREFORMAT_INVALID;

    SDL_GPUShader *shader(const char *name, bool frag, int samplers, int uniforms);
    SDL_GPUGraphicsPipeline *pipeline(const char *vs, const char *fs, int vUni, int fTex, int fUni, SDL_GPUCullMode cull, int layout, SDL_GPUTextureFormat color, bool blend = false, int colors = 1);
    SDL_GPUTexture *target(int w, int h, SDL_GPUTextureFormat f, bool isDepth = false);
    void loadTextures();
    void loadMeshes();
    void post(SDL_GPUCommandBuffer *cmd, SDL_GPUGraphicsPipeline *p, SDL_GPUTexture *to, SDL_GPUTexture *map, SDL_GPUSampler *s, SDL_GPUTexture *glow, const void *uni);
};
