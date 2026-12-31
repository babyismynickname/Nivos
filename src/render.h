#pragma once
// 画面：影子、场景、角色、后期。画什么由游戏每帧交来的 View 决定
#include "scene.h"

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

// 一盏小灯。最多 5 盏
struct Light { V3 pos; float power, reach; unsigned color; bool flicker; };

struct Mesh { Uint32 first = 0, count = 0; int offset = 0; };

struct Stats { int draws = 0, shadowDraws = 0; float textureMB = 0; };

struct Renderer {
    SDL_GPUDevice *dev = nullptr;
    Stats stats;

    void init(SDL_Window *win, const Scene &scene, const Pet &pet, const std::vector<Light> &lights); // win 可以是空的：只截图
    void resize(int w, int h);
    void frame(const View &v, SDL_GPUCommandBuffer *cmd, SDL_GPUTexture *out, bool toFile); // toFile：画到截图用的画布
    // 截图：path 存 png；raw 不空时，把后期之前、之后的场景画布也存下来，查问题用
    void shot(const View &v, const std::string &path, const std::string &raw);
    int w = 0, h = 0, lowW = 0, lowH = 0; // 窗口大小；场景画布大小
    float unit = 1;                        // 场景画布里几个点算一格（540 格高）

private:
    struct Tex { SDL_GPUTexture *t = nullptr; SDL_GPUSampler *s = nullptr; };

    const Scene *scene_ = nullptr;
    Pet petLook;
    std::vector<Light> lights;
    std::vector<Tex> tex;
    Tex white, petTex;
    std::vector<int> order; // 按管线、贴图排好的绘制顺序
    SDL_GPUBuffer *vb = nullptr, *ib = nullptr, *inst = nullptr, *dyn = nullptr;
    SDL_GPUTransferBuffer *dynUp = nullptr;
    Mesh petMesh, quad, ring;
    float petSize = 1, petLow = 0;
    SDL_GPUGraphicsPipeline *scene[3][3] = {}, *glass[2] = {}, *shadow[2][3] = {}, *pet = nullptr, *petLine = nullptr;
    SDL_GPUGraphicsPipeline *comp = nullptr, *bright = nullptr, *blur = nullptr, *finShot = nullptr, *finWin = nullptr;
    SDL_GPUSampler *sRepeat = nullptr, *sClamp = nullptr, *sPixel = nullptr, *sNearest = nullptr, *sLinear = nullptr, *sShadow = nullptr;
    SDL_GPUTexture *shadowMap = nullptr, *rt = nullptr, *depth = nullptr, *ao = nullptr, *half1 = nullptr, *half2 = nullptr;
    int halfW = 1, halfH = 1; // 泛光用的小画布
    SDL_GPUTextureFormat winFormat = SDL_GPU_TEXTUREFORMAT_INVALID;

    SDL_GPUShader *shader(const char *name, bool frag, int samplers, int uniforms);
    SDL_GPUGraphicsPipeline *pipeline(const char *vs, const char *fs, int vUni, int fTex, int fUni, SDL_GPUCullMode cull, int layout, SDL_GPUTextureFormat color, bool blend = false);
    SDL_GPUTexture *target(int w, int h, SDL_GPUTextureFormat f, bool isDepth = false);
    void loadTextures();
    void loadMeshes();
    void post(SDL_GPUCommandBuffer *cmd, SDL_GPUGraphicsPipeline *p, SDL_GPUTexture *to, SDL_GPUTexture *map, SDL_GPUSampler *s, SDL_GPUTexture *glow, const void *uni);
};
