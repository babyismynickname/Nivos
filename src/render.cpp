#include "render.h"
#include <atomic>
#include <cstring>
#include <map>
#include <thread>
#include <tuple>

constexpr int LOWH = 540;       // 描边、遮蔽的粗细按「竖着 540 格」算，换分辨率看着一样粗
constexpr int SHADOW = 4096;
constexpr float NEAR_ = .5f, FAR_ = 200;
constexpr auto HDR = SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT;
constexpr auto DEPTH = SDL_GPU_TEXTUREFORMAT_D32_FLOAT;
constexpr auto SHOT = SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM;
enum Layout { SCENE, PET, NONE };

template <class T> static T *check(T *p, const char *what) { if (!p) fail(std::string("显卡资源建不出来：") + what); return p; }

// ───── 和着色器里的 cbuffer 一一对应，全部用 4 个一组，免得对不齐 ─────
struct VFrame { Mat viewProj, shadowMat; V4 misc; };
struct VObj { Mat model; V4 uvT; };
struct FFrame { V4 sunDir, sunCol, fillDir, fillCol, sky, ground, firePos[5], fireCol[5], misc; };
struct FMat { V4 color, emissive, flags; };
struct Post { V4 size, par, sun; };
struct PetFrame { Mat viewProj, view, proj; V4 misc; };
struct PetObj { Mat model; V4 line; };
struct PetMat { V4 body, cheek, cream, blush, dark, foot, eye; };

// ───── 建管线 ─────
SDL_GPUShader *Renderer::shader(const char *name, bool frag, int samplers, int uniforms) {
    auto code = readFile(std::string(SDL_GetBasePath()) + "shaders/" + name + ".dxil");
    SDL_GPUShaderCreateInfo c{};
    c.code = code.data(); c.code_size = code.size(); c.entrypoint = "main"; c.format = SDL_GPU_SHADERFORMAT_DXIL;
    c.stage = frag ? SDL_GPU_SHADERSTAGE_FRAGMENT : SDL_GPU_SHADERSTAGE_VERTEX;
    c.num_samplers = samplers; c.num_uniform_buffers = uniforms;
    return check(SDL_CreateGPUShader(dev, &c), name);
}

SDL_GPUGraphicsPipeline *Renderer::pipeline(const char *vs, const char *fs, int vUni, int fTex, int fUni, SDL_GPUCullMode cull, int layout, SDL_GPUTextureFormat color, bool blend, int colors) {
    using F = SDL_GPUVertexElementFormat;
    const F f2 = SDL_GPU_VERTEXELEMENTFORMAT_FLOAT2, f3 = SDL_GPU_VERTEXELEMENTFORMAT_FLOAT3, f4 = SDL_GPU_VERTEXELEMENTFORMAT_FLOAT4;
    SDL_GPUVertexAttribute a[8] = {{0, 0, f3, 0}, {1, 0, SDL_GPU_VERTEXELEMENTFORMAT_SHORT4_NORM, 12}, {2, 0, f2, 20}, {3, 0, SDL_GPU_VERTEXELEMENTFORMAT_HALF4, 28}};
    int na = layout == PET ? 3 : 4, nb = 1;
    SDL_GPUVertexBufferDescription b[2] = {{0, sizeof(Vertex), SDL_GPU_VERTEXINPUTRATE_VERTEX, 0}, {1, sizeof(Instance), SDL_GPU_VERTEXINPUTRATE_INSTANCE, 0}};
    if (layout == SCENE) { for (int i = 0; i < 4; i++) a[na++] = {Uint32(4 + i), 1, f4, Uint32(i * 16)}; nb = 2; }
    if (layout == NONE) na = nb = 0;

    SDL_GPUShader *v = shader(vs, false, 0, vUni), *f = shader(fs, true, fTex, fUni);
    SDL_GPUColorTargetDescription cts[3] = {}, &ct = cts[0];
    for (auto &c : cts) c.format = color;
    if (blend) {
        ct.blend_state.enable_blend = true;
        ct.blend_state.src_color_blendfactor = SDL_GPU_BLENDFACTOR_SRC_ALPHA; ct.blend_state.dst_color_blendfactor = SDL_GPU_BLENDFACTOR_ONE_MINUS_SRC_ALPHA;
        ct.blend_state.src_alpha_blendfactor = SDL_GPU_BLENDFACTOR_ONE; ct.blend_state.dst_alpha_blendfactor = SDL_GPU_BLENDFACTOR_ONE_MINUS_SRC_ALPHA;
        ct.blend_state.color_blend_op = ct.blend_state.alpha_blend_op = SDL_GPU_BLENDOP_ADD;
    }
    SDL_GPUGraphicsPipelineCreateInfo p{};
    p.vertex_shader = v; p.fragment_shader = f;
    p.vertex_input_state = {b, (Uint32)nb, a, (Uint32)na};
    p.primitive_type = SDL_GPU_PRIMITIVETYPE_TRIANGLELIST;
    p.rasterizer_state.cull_mode = cull; p.rasterizer_state.front_face = SDL_GPU_FRONTFACE_COUNTER_CLOCKWISE; p.rasterizer_state.enable_depth_clip = true;
    p.target_info.color_target_descriptions = cts; p.target_info.num_color_targets = color == SDL_GPU_TEXTUREFORMAT_INVALID ? 0 : colors;
    if (layout != NONE) {
        p.target_info.has_depth_stencil_target = true; p.target_info.depth_stencil_format = DEPTH;
        p.depth_stencil_state.enable_depth_test = true; p.depth_stencil_state.enable_depth_write = !blend; p.depth_stencil_state.compare_op = SDL_GPU_COMPAREOP_LESS_OR_EQUAL;
    }
    auto *r = check(SDL_CreateGPUGraphicsPipeline(dev, &p), fs);
    SDL_ReleaseGPUShader(dev, v);
    SDL_ReleaseGPUShader(dev, f);
    return r;
}

SDL_GPUTexture *Renderer::target(int tw, int th, SDL_GPUTextureFormat f, bool isDepth) {
    SDL_GPUTextureCreateInfo c{};
    c.type = SDL_GPU_TEXTURETYPE_2D; c.format = f; c.width = tw; c.height = th; c.layer_count_or_depth = 1; c.num_levels = 1;
    c.usage = SDL_GPU_TEXTUREUSAGE_SAMPLER | (isDepth ? SDL_GPU_TEXTUREUSAGE_DEPTH_STENCIL_TARGET : SDL_GPU_TEXTUREUSAGE_COLOR_TARGET);
    return check(SDL_CreateGPUTexture(dev, &c), "画布");
}

void Renderer::init(SDL_Window *win, Scene &s, const Pet &p, const std::vector<Light> &l) {
    scene_ = &s;
    petLook = p;
    lights = l;
    dev = SDL_CreateGPUDevice(SDL_GPU_SHADERFORMAT_DXIL, SDL_GetHintBoolean("NIVOS_GPU_DEBUG", false), nullptr);
    if (!dev) fail("显卡打不开，需要支持 DirectX 12 的显卡和驱动");
    if (win) { if (!SDL_ClaimWindowForGPUDevice(dev, win)) fail("窗口接不上显卡"); winFormat = SDL_GetGPUSwapchainTextureFormat(dev, win); }

    auto sampler = [&](SDL_GPUFilter mn, SDL_GPUFilter mg, bool mip, bool repeat, float aniso, bool cmp) {
        SDL_GPUSamplerCreateInfo c{};
        c.min_filter = mn; c.mag_filter = mg; c.mipmap_mode = mip ? SDL_GPU_SAMPLERMIPMAPMODE_LINEAR : SDL_GPU_SAMPLERMIPMAPMODE_NEAREST;
        c.address_mode_u = c.address_mode_v = c.address_mode_w = repeat ? SDL_GPU_SAMPLERADDRESSMODE_REPEAT : SDL_GPU_SAMPLERADDRESSMODE_CLAMP_TO_EDGE;
        c.max_lod = mip ? 1000.f : 0.f;
        c.enable_anisotropy = aniso > 1; c.max_anisotropy = aniso;
        c.enable_compare = cmp; c.compare_op = SDL_GPU_COMPAREOP_LESS_OR_EQUAL;
        return check(SDL_CreateGPUSampler(dev, &c), "取样器");
    };
    const auto N = SDL_GPU_FILTER_NEAREST, L = SDL_GPU_FILTER_LINEAR;
    sRepeat = sampler(L, L, true, true, 8, false);  // 场景贴图
    sClamp = sampler(L, L, true, false, 8, false);
    sPixel = sampler(L, L, false, false, 0, false); // 花草图集
    sNearest = sampler(N, N, false, false, 0, false);
    sLinear = sampler(L, L, false, false, 0, false);
    sShadow = sampler(L, L, false, false, 0, true);

    const SDL_GPUCullMode CULL[3] = {SDL_GPU_CULLMODE_BACK, SDL_GPU_CULLMODE_FRONT, SDL_GPU_CULLMODE_NONE};
    const char *FS[3] = {"scene.frag", "scene.frag.CUT", "scene.frag.UNLIT"}, *FSWHY[3] = {"scene.frag.WHY", "scene.frag.CUT_WHY", "scene.frag.UNLIT_WHY"};
    const auto NOCOLOR = SDL_GPU_TEXTUREFORMAT_INVALID;
    for (int s = 0; s < 3; s++) {
        for (int k = 0; k < 3; k++) scene[k][s] = pipeline("scene.vert", FS[k], 2, 2, 2, CULL[s], SCENE, HDR);
        if (headless) for (int k = 0; k < 3; k++) sceneWhy[k][s] = pipeline("scene.vert", FSWHY[k], 2, 2, 2, CULL[s], SCENE, HDR);
        if (headless) what[s] = pipeline("scene.vert.WHO", "pick.frag", 2, 1, 1, CULL[s], SCENE, SDL_GPU_TEXTUREFORMAT_R32G32B32A32_FLOAT, false, 3);
        SDL_GPUCullMode back = CULL[s == 2 ? 2 : 1 - s]; // 影子图里画背面，少出斑纹
        shadow[0][s] = pipeline("scene.vert.SHADOW", "shadow.frag", 2, 0, 0, back, SCENE, NOCOLOR);
        shadow[1][s] = pipeline("scene.vert.SHADOW", "shadow.frag.CUT", 2, 1, 1, back, SCENE, NOCOLOR);
    }
    glass[0] = pipeline("scene.vert", "scene.frag", 2, 2, 2, SDL_GPU_CULLMODE_FRONT, SCENE, HDR, true);
    glass[1] = pipeline("scene.vert", "scene.frag", 2, 2, 2, SDL_GPU_CULLMODE_BACK, SCENE, HDR, true);
    pet = pipeline("pet.vert", "pet.frag", 2, 1, 1, SDL_GPU_CULLMODE_BACK, PET, HDR);
    petLine = pipeline("pet.vert.LINE", "pet.frag.LINE", 2, 0, 0, SDL_GPU_CULLMODE_FRONT, PET, HDR);
    comp = pipeline("post.vert", "comp.frag", 0, 2, 1, SDL_GPU_CULLMODE_NONE, NONE, HDR);
    bright = pipeline("post.vert", "bright.frag", 0, 2, 1, SDL_GPU_CULLMODE_NONE, NONE, HDR);
    blur = pipeline("post.vert", "blur.frag", 0, 2, 1, SDL_GPU_CULLMODE_NONE, NONE, HDR);
    finShot = pipeline("post.vert", "fin.frag", 0, 3, 1, SDL_GPU_CULLMODE_NONE, NONE, SHOT);
    if (headless) {
        whatLine = pipeline("pet.vert.LINE", "pick.frag.PET", 2, 0, 0, SDL_GPU_CULLMODE_FRONT, PET, SDL_GPU_TEXTUREFORMAT_R32G32B32A32_FLOAT, false, 3);
        compWhy = pipeline("post.vert", "comp.frag.WHY", 0, 2, 1, SDL_GPU_CULLMODE_NONE, NONE, HDR);
        finWhy = pipeline("post.vert", "fin.frag.WHY", 0, 3, 1, SDL_GPU_CULLMODE_NONE, NONE, SHOT);
    }
    if (win) finWin = pipeline("post.vert", "fin.frag", 0, 3, 1, SDL_GPU_CULLMODE_NONE, NONE, winFormat);

    shadowMap = target(SHADOW, SHADOW, DEPTH, true);
    loadTextures();
    loadMeshes();
}

// ───── 贴图：多线程解码，再传给显卡 ─────
size_t Renderer::upload(SDL_GPUCommandBuffer *cmd, SDL_Surface *img, bool pixel, bool repeat, Tex &to) {
    Uint32 W = img->w, H = img->h, n = W * H * 4, levels = 1;
    if (!pixel) while ((std::max(W, H) >> levels) > 0) levels++;
    SDL_GPUTextureCreateInfo c{};
    c.type = SDL_GPU_TEXTURETYPE_2D; c.format = SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM_SRGB; c.width = W; c.height = H; c.layer_count_or_depth = 1; c.num_levels = levels;
    c.usage = SDL_GPU_TEXTUREUSAGE_SAMPLER | (levels > 1 ? SDL_GPU_TEXTUREUSAGE_COLOR_TARGET : 0);
    to.t = check(SDL_CreateGPUTexture(dev, &c), "贴图");
    to.s = pixel ? sPixel : repeat ? sRepeat : sClamp;
    to.w = W; to.h = H;
    SDL_GPUTransferBufferCreateInfo tc{SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD, n, 0};
    auto *tb = check(SDL_CreateGPUTransferBuffer(dev, &tc), "上传缓冲");
    auto *dst = (Uint8 *)SDL_MapGPUTransferBuffer(dev, tb, false);
    for (Uint32 y = 0; y < H; y++) std::memcpy(dst + y * W * 4, (Uint8 *)img->pixels + y * img->pitch, W * 4);
    SDL_UnmapGPUTransferBuffer(dev, tb);
    auto *cp = SDL_BeginGPUCopyPass(cmd);
    SDL_GPUTextureTransferInfo src{tb, 0, W, H};
    SDL_GPUTextureRegion reg{};
    reg.texture = to.t; reg.w = W; reg.h = H; reg.d = 1;
    SDL_UploadToGPUTexture(cp, &src, &reg, false);
    SDL_EndGPUCopyPass(cp);
    if (levels > 1) SDL_GenerateMipmapsForGPUTexture(cmd, to.t);
    SDL_ReleaseGPUTransferBuffer(dev, tb);
    return levels > 1 ? size_t(n) * 4 / 3 : n;
}
void Renderer::loadTextures() {
    struct Job { const Uint8 *png; size_t size; bool repeat, pixel; Tex *to; SDL_Surface *img; };
    std::vector<Job> jobs;
    auto petPng = readFile(asset(petLook.texture));
    tex.resize(scene_->textures.size());
    for (size_t i = 0; i < tex.size(); i++) { auto &t = scene_->textures[i]; jobs.push_back({t.png, (size_t)t.size, t.repeat != 0, t.nearest != 0, &tex[i], nullptr}); }
    jobs.push_back({petPng.data(), petPng.size(), true, false, &petTex, nullptr});

    std::atomic<size_t> next{0};
    std::vector<std::thread> pool;
    for (unsigned k = 0; k < std::clamp(std::thread::hardware_concurrency(), 1u, 12u); k++) pool.emplace_back([&] {
        for (size_t i; (i = next++) < jobs.size();) {
            SDL_Surface *s = SDL_LoadPNG_IO(SDL_IOFromConstMem(jobs[i].png, jobs[i].size), true);
            if (s && s->format != SDL_PIXELFORMAT_RGBA32) { SDL_Surface *c = SDL_ConvertSurface(s, SDL_PIXELFORMAT_RGBA32); SDL_DestroySurface(s); s = c; }
            jobs[i].img = s;
        }
    });
    for (auto &t : pool) t.join();

    static Uint32 one = 0xffffffff;
    Job w{nullptr, 0, true, false, &white, SDL_CreateSurfaceFrom(1, 1, SDL_PIXELFORMAT_RGBA32, &one, 4)};
    jobs.push_back(w);

    SDL_GPUCommandBuffer *cmd = nullptr;
    size_t batch = 0;
    double bytes = 0;
    for (auto &j : jobs) {
        if (!j.img) fail("场景包里有贴图解不开，请重新导出");
        if (!cmd) cmd = SDL_AcquireGPUCommandBuffer(dev);
        size_t n = size_t(j.img->w) * j.img->h * 4;
        bytes += upload(cmd, j.img, j.pixel, j.repeat, *j.to);
        SDL_DestroySurface(j.img);
        if ((batch += n) > 64u << 20) { SDL_SubmitGPUCommandBuffer(cmd); cmd = nullptr; batch = 0; }
    }
    if (cmd) SDL_SubmitGPUCommandBuffer(cmd);
    stats.textureMB = (float)(bytes / 1048576);
}

// ───── 网格 ─────
static std::vector<Vertex> loadPet(const std::string &name, float height, std::vector<Uint32> &idx, float &size, float &low);

void Renderer::loadMeshes() {
    for (auto **b : {&vb, &ib, &inst, &dyn}) if (*b) SDL_ReleaseGPUBuffer(dev, *b); // 场景临时改过，整个重传
    if (dynUp) SDL_ReleaseGPUTransferBuffer(dev, dynUp);
    stale = false;
    std::vector<Vertex> v = scene_->verts;
    std::vector<Uint32> ix = scene_->indices;
    { // 飘的小片用的 1×1 小方片
        quad = {(Uint32)ix.size(), 6, (int)v.size()};
        for (int k = 0; k < 4; k++) { Vertex q{}; q.pos[0] = k == 0 || k == 3 ? -.5f : .5f; q.pos[1] = k < 2 ? -.5f : .5f; q.nrm[2] = 32767; q.col[0] = q.col[1] = q.col[2] = 0x3c00; v.push_back(q); }
        for (Uint32 k : {0, 1, 2, 0, 2, 3}) ix.push_back(k);
    }
    { // 落点：贴着地的一圈，外沿半径 1
        const int N = 40;
        ring = {(Uint32)ix.size(), N * 6, (int)v.size()};
        for (int k = 0; k < N * 2; k++) { float a = k / 2 * 2 * PI / N, r = k % 2 ? 1.f : .72f; Vertex q{}; q.pos[0] = std::cos(a) * r; q.pos[2] = std::sin(a) * r; q.nrm[1] = 32767; q.col[0] = q.col[1] = q.col[2] = 0x3c00; v.push_back(q); }
        for (Uint32 k = 0; k < N; k++) for (Uint32 c : {0, 1, 2, 2, 1, 3}) ix.push_back((k * 2 + c) % (N * 2));
    }
    std::vector<Uint32> pi;
    auto pv = loadPet(petLook.model, petLook.height, pi, petSize, petLow);
    petMesh = {(Uint32)ix.size(), (Uint32)pi.size(), (int)v.size()};
    v.insert(v.end(), pv.begin(), pv.end());
    ix.insert(ix.end(), pi.begin(), pi.end());

    auto buffer = [&](const void *data, size_t n, SDL_GPUBufferUsageFlags u) {
        SDL_GPUBufferCreateInfo c{u, (Uint32)n, 0};
        auto *b = check(SDL_CreateGPUBuffer(dev, &c), "网格");
        if (!data) return b;
        SDL_GPUTransferBufferCreateInfo tc{SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD, (Uint32)n, 0};
        auto *tb = check(SDL_CreateGPUTransferBuffer(dev, &tc), "上传缓冲");
        std::memcpy(SDL_MapGPUTransferBuffer(dev, tb, false), data, n);
        SDL_UnmapGPUTransferBuffer(dev, tb);
        auto *cmd = SDL_AcquireGPUCommandBuffer(dev);
        auto *cp = SDL_BeginGPUCopyPass(cmd);
        SDL_GPUTransferBufferLocation s{tb, 0};
        SDL_GPUBufferRegion d{b, 0, (Uint32)n};
        SDL_UploadToGPUBuffer(cp, &s, &d, false);
        SDL_EndGPUCopyPass(cp);
        SDL_SubmitGPUCommandBuffer(cmd);
        SDL_ReleaseGPUTransferBuffer(dev, tb);
        return b;
    };
    const auto VU = SDL_GPU_BUFFERUSAGE_VERTEX, IU = SDL_GPU_BUFFERUSAGE_INDEX;
    vb = buffer(v.data(), v.size() * sizeof(Vertex), VU);
    ib = buffer(ix.data(), ix.size() * 4, IU);
    inst = buffer(scene_->instances.data(), scene_->instances.size() * sizeof(Instance), VU);
    Uint32 dn = Uint32((scene_->bits.size() + 91) * sizeof(Instance));
    dyn = buffer(nullptr, dn, VU);
    SDL_GPUTransferBufferCreateInfo tc{SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD, dn, 0};
    dynUp = check(SDL_CreateGPUTransferBuffer(dev, &tc), "上传缓冲");

    order.resize(scene_->draws.size());
    for (size_t i = 0; i < order.size(); i++) order[i] = (int)i;
    auto key = [&](int i) { auto &m = scene_->materials[scene_->draws[i].mat]; return std::make_tuple(m.lit, m.side, m.emissive.w > 0 || m.cut, m.tex, scene_->draws[i].mat); };
    std::stable_sort(order.begin(), order.end(), [&](int a, int b) { return key(a) < key(b); });
}

// ───── 每帧 ─────
void Renderer::resize(int nw, int nh) {
    if (nw == w && nh == h) return;
    w = nw; h = nh;
    int k = h <= 1600 ? 2 : 1; // 多画几倍再缩回来，边缘才平滑
    lowW = w * k;
    lowH = h * k;
    unit = lowH / (float)LOWH;
    halfW = std::max(1, (int)(lowW / unit / 2));
    halfH = std::max(1, (int)(lowH / unit / 2));
    for (auto **t : {&rt, &depth, &ao, &half1, &half2}) if (*t) SDL_ReleaseGPUTexture(dev, *t);
    rt = target(lowW, lowH, HDR);
    depth = target(lowW, lowH, DEPTH, true);
    ao = target(lowW, lowH, HDR);
    half1 = target(halfW, halfH, HDR);
    half2 = target(halfW, halfH, HDR);
}

struct Frustum {
    V4 p[6];
    explicit Frustum(const Mat &m) {
        V4 r[4];
        for (int i = 0; i < 4; i++) r[i] = {m.at(i, 0), m.at(i, 1), m.at(i, 2), m.at(i, 3)};
        auto mix = [&](V4 a, float s, V4 b) { V4 q{a.x + s * b.x, a.y + s * b.y, a.z + s * b.z, a.w + s * b.w}; float l = std::sqrt(q.x * q.x + q.y * q.y + q.z * q.z); return V4{q.x / l, q.y / l, q.z / l, q.w / l}; };
        p[0] = mix(r[3], 1, r[0]); p[1] = mix(r[3], -1, r[0]); p[2] = mix(r[3], 1, r[1]); p[3] = mix(r[3], -1, r[1]); p[4] = mix(r[2], 0, r[0]); p[5] = mix(r[3], -1, r[2]);
    }
    bool sees(V3 c, float r) const { for (auto &q : p) if (q.x * c.x + q.y * c.y + q.z * c.z + q.w < -r) return false; return true; }
};

void Renderer::post(SDL_GPUCommandBuffer *cmd, SDL_GPUGraphicsPipeline *p, SDL_GPUTexture *to, SDL_GPUTexture *map, SDL_GPUSampler *s, SDL_GPUTexture *glow, const void *uni) {
    SDL_GPUColorTargetInfo c{};
    c.texture = to; c.load_op = SDL_GPU_LOADOP_DONT_CARE; c.store_op = SDL_GPU_STOREOP_STORE;
    auto *rp = SDL_BeginGPURenderPass(cmd, &c, 1, nullptr);
    SDL_BindGPUGraphicsPipeline(rp, p);
    SDL_GPUTextureSamplerBinding b[3] = {{map, s}, {depth, sNearest}, {glow, sLinear}};
    SDL_BindGPUFragmentSamplers(rp, 0, b, glow ? 3 : 2);
    SDL_PushGPUFragmentUniformData(cmd, 0, uni, sizeof(Post));
    SDL_DrawGPUPrimitives(rp, 3, 1, 0, 0);
    SDL_EndGPURenderPass(rp);
}

Mat Renderer::proj() const { return perspective(2 * std::atan(std::tan(FOV / 2) * lowH / unit / LOWH), lowW / (float)lowH, NEAR_, FAR_); }

void Renderer::frame(const View &g, SDL_GPUCommandBuffer *cmd, SDL_GPUTexture *out, bool toFile, SDL_GPUTexture *const *ask) {
    if (stale) loadMeshes();
    const double t = g.time;
    // 镜头和太阳
    Mat view = lookAt(g.eye, g.target);
    Mat proj = this->proj(), vp = proj * view;
    const V3 SO{-11, 13, -5.5f}, SF = normalize(SO), SR = normalize(cross({0, 1, 0}, SF)), SU = cross(SF, SR);
    Mat sunVP;
    { // 影子范围跟着镜头走；按影子图的一格对齐，走路时影子边不抖
        float q = 1 + std::floor(g.wide * 8 + .5f) / 8, a = 34 * q / SHADOW, b = 29 * q / SHADOW;
        float r = std::floor(dot(g.sunAt, SR) / a + .5f) * a, u = std::floor(dot(g.sunAt, SU) / b + .5f) * b, f = dot(g.sunAt, SF);
        V3 p = SR * r + SU * u + SF * f;
        sunVP = ortho(-17 * q, 17 * q, -15 * q, 14 * q, -40, 60) * lookAt(p + SO, p);
    }
    Mat half;
    half.at(0, 0) = half.at(1, 1) = .5f; half.at(0, 3) = half.at(1, 3) = .5f;

    // 会动的小东西：飘的小片、水珠、落点
    Uint32 nBits = (Uint32)scene_->bits.size();
    const bool mark = g.mark;
    {
        auto *I = (Instance *)SDL_MapGPUTransferBuffer(dev, dynUp, true);
        auto put = [&](Instance &d, const Mat &m, V3 c) { for (int r = 0; r < 3; r++) for (int k = 0; k < 4; k++) d.row[r][k] = m.at(r, k); d.col[0] = c.x; d.col[1] = c.y; d.col[2] = c.z; d.col[3] = 1; };
        for (Uint32 i = 0; i < nBits; i++) {
            const Bit &b = scene_->bits[i];
            bool gold = b.gold > .5f;
            float y = (float)std::fmod(b.y + 40 - t * (gold ? -.07 : .22), 4.2);
            auto wrap = [](float v, float c) { return std::fmod(std::fmod(v - c + 8, 16.f) + 16, 16.f) - 8 + c; };
            put(I[i], compose({wrap(b.x, g.center.x) + (float)std::sin(t * .6 + b.k) * .5f, y + .1f, wrap(b.z, g.center.z)}, euler((float)(t * 1.3 + b.k), b.k, (float)(t + b.k)), {gold ? .03f : .07f, gold ? .03f : .04f, 1}), b.col);
        }
        for (int i = 0; i < 90; i++) {
            double u = std::fmod(t * .9 + i * .618, 1.), a = std::fmod(std::sin(i * 12.9898) * 43758.5, 1.) * 6.2832, r = u * (.45 + (i % 7) * .035);
            put(I[nBits + i], compose({(float)(scene_->sprayX + std::cos(a) * r), (float)(1.2 + u * 1.5 - u * u * 2.25), (float)(scene_->sprayZ + std::sin(a) * r)}, {}), {1, 1, 1});
        }
        { // 落点：刚点下去大一圈，很快收小
            V3 m = mark ? g.markAt : V3{};
            m.y = .04f;
            // 往镜头挪一点、同时缩一点：看着位置大小不变，又不会被石板的起伏埋住
            float d = length(g.eye - m), near_ = 1 - .4f / d, s = (.2f + .16f * std::exp(-g.markAge * 9)) * std::max(1.f, d / 20) * near_;
            put(I[nBits + 90], compose(g.eye + (m - g.eye) * near_, {}, {s, 1, s}), hex(0xfff6e4));
        }
        SDL_UnmapGPUTransferBuffer(dev, dynUp);
        auto *cp = SDL_BeginGPUCopyPass(cmd);
        SDL_GPUTransferBufferLocation s{dynUp, 0};
        SDL_GPUBufferRegion d{dyn, 0, Uint32((nBits + 91) * sizeof(Instance))};
        SDL_UploadToGPUBuffer(cp, &s, &d, true);
        SDL_EndGPUCopyPass(cp);
    }

    Mat spinM = compose(scene_->spin, axisAngle({0, 0, 1}, (float)std::fmod(-t * .55, 6.283185307179586)));
    const Mat I4;
    auto model = [&](int attach) -> const Mat & { return attach == SPIN ? spinM : I4; };
    float F = std::floor((float)std::fmod(t * 4, 512.)), F5 = (float)std::fmod(std::floor(t * 5), 256.), F3 = (float)std::fmod(std::floor(t * 3), 256.), F6 = (float)std::fmod(std::floor(t * 6), 512.);
    auto uvOf = [&](const Material &m) { V4 u = m.uv; if (m.tex >= 0) { auto &x = tex[m.tex]; u = {u.x * x.kx, u.y * x.ky, u.z * x.kx, u.w * x.ky}; } if (m.anim == 1) { u.z = F5 / 256; u.w = F3 / 256; } if (m.anim == 2) u.z = F / 512; if (m.anim == 3) { u.z = F / 512; u.w = F6 / 512; } return u; };
    Mat petM = compose(g.petPos, axisAngle({0, 1, 0}, g.petYaw)) * compose({0, -petLow * petSize, 0}, {}, {petSize, petSize, petSize});

    stats.draws = stats.shadowDraws = 0;
    SDL_GPURenderPass *rp = nullptr;
    auto bindScene = [&](SDL_GPUBuffer *instances) { SDL_GPUBufferBinding b[2] = {{vb, 0}, {instances, 0}}; SDL_BindGPUVertexBuffers(rp, 0, b, 2); SDL_GPUBufferBinding i{ib, 0}; SDL_BindGPUIndexBuffer(rp, &i, SDL_GPU_INDEXELEMENTSIZE_32BIT); };
    auto visible = [&](const Draw &d, const Frustum &f) { return d.attach == STATIC ? f.sees(d.center, d.radius) : d.attach == SPIN ? f.sees(scene_->spin, 6) : true; };

    // ── 影子图 ──
    VFrame vs{sunVP, {}, {(float)t}};
    SDL_PushGPUVertexUniformData(cmd, 0, &vs, sizeof vs);
    {
        SDL_GPUDepthStencilTargetInfo dt{};
        dt.texture = shadowMap; dt.clear_depth = 1; dt.load_op = SDL_GPU_LOADOP_CLEAR; dt.store_op = SDL_GPU_STOREOP_STORE; dt.cycle = true;
        dt.stencil_load_op = SDL_GPU_LOADOP_DONT_CARE; dt.stencil_store_op = SDL_GPU_STOREOP_DONT_CARE;
        rp = SDL_BeginGPURenderPass(cmd, nullptr, 0, &dt);
        Frustum fr(sunVP);
        bindScene(inst);
        SDL_GPUGraphicsPipeline *cur = nullptr;
        int curTex = -2, curObj = -2;
        float curCut = 0;
        for (int i : order) {
            const Draw &d = scene_->draws[i];
            const Material &m = scene_->materials[d.mat];
            if (!(d.flags & CAST) || d.attach == DROPS || !visible(d, fr)) continue;
            bool test = m.emissive.w > 0;
            auto *p = shadow[test][m.side];
            if (p != cur) { SDL_BindGPUGraphicsPipeline(rp, cur = p); curTex = -2; }
            if (test && (curTex != m.tex || curCut != m.emissive.w)) { SDL_GPUTextureSamplerBinding b{tex[m.tex].t, tex[m.tex].s}; SDL_BindGPUFragmentSamplers(rp, 0, &b, 1); V4 c{m.emissive.w}; SDL_PushGPUFragmentUniformData(cmd, 0, &c, sizeof c); curTex = m.tex; curCut = m.emissive.w; }
            int obj = d.attach || test ? -1 : 0;
            if (obj < 0 || obj != curObj) { VObj o{model(d.attach), test ? uvOf(m) : V4{1, 1, 0, 0}}; SDL_PushGPUVertexUniformData(cmd, 1, &o, sizeof o); curObj = obj; }
            SDL_DrawGPUIndexedPrimitives(rp, d.indexCount, d.instanceCount, d.firstIndex, d.vertexOffset, d.firstInstance);
            stats.shadowDraws++;
        }
        { VObj o{petM, {1, 1, 0, 0}}; SDL_PushGPUVertexUniformData(cmd, 1, &o, sizeof o); SDL_BindGPUGraphicsPipeline(rp, shadow[0][0]); SDL_DrawGPUIndexedPrimitives(rp, petMesh.count, 1, petMesh.first, petMesh.offset, 0); }
        SDL_EndGPURenderPass(rp);
    }

    // ── 场景 ──
    vs = {vp, half * sunVP, {(float)std::fmod(t, 3600.)}};
    SDL_PushGPUVertexUniformData(cmd, 0, &vs, sizeof vs);
    {
        FFrame ff{};
        ff.sunDir = v4(SF); ff.sunCol = v4(hex(look.sun.color) * look.sun.power);
        ff.fillDir = v4(normalize({-3, 5, 9})); ff.fillCol = v4(hex(look.fill.color) * look.fill.power);
        ff.sky = v4(hex(look.sky.color) * look.sky.power); ff.ground = v4(hex(look.ground.color) * look.ground.power);
        for (size_t i = 0; i < lights.size() && i < 5; i++) { // 着色器里最多 5 盏
            const Light &f = lights[i];
            float k = f.flicker ? (float)(1 + std::sin(t * 13) * .12 + std::sin(t * 7.3) * .1) : 1.f;
            ff.firePos[i] = v4(f.pos, f.reach);
            ff.fireCol[i] = v4(hex(f.color) * (f.power * k));
        }
        ff.misc = {(float)lowH, g.cut, (float)step, 0};
        SDL_PushGPUFragmentUniformData(cmd, 0, &ff, sizeof ff);

        SDL_GPUColorTargetInfo ct{};
        V3 sky = hex(0xb8b2a2);
        ct.texture = rt; ct.clear_color = {sky.x, sky.y, sky.z, 1}; ct.load_op = SDL_GPU_LOADOP_CLEAR; ct.store_op = SDL_GPU_STOREOP_STORE; ct.cycle = true;
        SDL_GPUDepthStencilTargetInfo dt{};
        dt.texture = depth; dt.clear_depth = 1; dt.load_op = SDL_GPU_LOADOP_CLEAR; dt.store_op = SDL_GPU_STOREOP_STORE; dt.cycle = true;
        dt.stencil_load_op = SDL_GPU_LOADOP_DONT_CARE; dt.stencil_store_op = SDL_GPU_STOREOP_DONT_CARE;
        rp = SDL_BeginGPURenderPass(cmd, &ct, 1, &dt);
        Frustum fr(vp);
        bindScene(inst);
        SDL_GPUGraphicsPipeline *cur = nullptr;
        SDL_GPUTexture *curTex = nullptr;
        int curMat = -1;
        bool dirty = true; // 物体位置要不要重发
        auto draw = [&](const Draw &d, SDL_GPUGraphicsPipeline *p, const Mat &mm) {
            const Material &m = scene_->materials[d.mat];
            const Tex &x = m.tex < 0 ? white : tex[m.tex];
            if (p != cur) { SDL_BindGPUGraphicsPipeline(rp, cur = p); curTex = nullptr; }
            if (curTex != x.t) { SDL_GPUTextureSamplerBinding b[2] = {{x.t, x.s}, {shadowMap, sShadow}}; SDL_BindGPUFragmentSamplers(rp, 0, b, 2); curTex = x.t; }
            int id = d.mat * 4 + (d.flags & RECEIVE ? 1 : 0) + (d.flags & CARDS ? 2 : 0);
            if (id != curMat || d.attach || dirty) {
                FMat f{m.color, m.emissive, {d.flags & RECEIVE ? 1.f : 0.f, d.flags & CARDS ? 1.f : 0.f, m.side == 2 ? 1.f : 0.f, m.cut ? 1.f : 0.f}};
                SDL_PushGPUFragmentUniformData(cmd, 1, &f, sizeof f);
                VObj o{mm, uvOf(m)};
                SDL_PushGPUVertexUniformData(cmd, 1, &o, sizeof o);
                curMat = id;
                dirty = d.attach != STATIC;
            }
            SDL_DrawGPUIndexedPrimitives(rp, d.indexCount, d.instanceCount, d.firstIndex, d.vertexOffset, d.firstInstance);
            stats.draws++;
        };
        std::vector<const Draw *> panes;
        const Draw *drops = nullptr;
        for (int i : order) {
            const Draw &d = scene_->draws[i];
            const Material &m = scene_->materials[d.mat];
            if (!visible(d, fr)) continue;
            if (step && (d.attach == DROPS || m.transparent)) continue; // 挡在前面的不算，要看的是后面那一面
            if (d.attach == DROPS) { drops = &d; continue; }
            if (m.transparent) { panes.push_back(&d); continue; }
            auto *p = (step ? sceneWhy : scene)[!m.lit ? 2 : m.cut || m.emissive.w > 0 ? 1 : 0][m.side];
            draw(d, p, model(d.attach));
        }
        // 角色
        {
            PetFrame pf{vp, view, proj, {(float)std::fmod(t, 3600.)}};
            SDL_PushGPUVertexUniformData(cmd, 0, &pf, sizeof pf);
            PetObj po{petM, {.007f / petSize}};
            SDL_PushGPUVertexUniformData(cmd, 1, &po, sizeof po);
            PetMat pm{v4(hex(petLook.body)), v4(hex(petLook.cheek)), v4(hex(petLook.cream)), v4(hex(petLook.blush)), v4(hex(petLook.dark)), v4(hex(petLook.foot)), v4(g.eye)};
            SDL_BindGPUGraphicsPipeline(rp, pet);
            SDL_GPUTextureSamplerBinding b{petTex.t, petTex.s};
            SDL_BindGPUFragmentSamplers(rp, 0, &b, 1);
            SDL_PushGPUFragmentUniformData(cmd, 0, &pm, sizeof pm);
            SDL_DrawGPUIndexedPrimitives(rp, petMesh.count, 1, petMesh.first, petMesh.offset, 0);
            SDL_BindGPUGraphicsPipeline(rp, petLine);
            SDL_DrawGPUIndexedPrimitives(rp, petMesh.count, 1, petMesh.first, petMesh.offset, 0);
            SDL_PushGPUVertexUniformData(cmd, 0, &vs, sizeof vs);
            SDL_PushGPUFragmentUniformData(cmd, 0, &ff, sizeof ff);
        }
        // 水珠和飘的小片
        bindScene(dyn);
        cur = nullptr; dirty = true;
        if (drops && drops->indexCount) { Draw d = *drops; d.firstInstance = nBits; d.instanceCount = 90; draw(d, scene[2][0], I4); }
        if (!step) {
            SDL_BindGPUGraphicsPipeline(rp, scene[2][2]);
            SDL_GPUTextureSamplerBinding b[2] = {{white.t, white.s}, {shadowMap, sShadow}};
            SDL_BindGPUFragmentSamplers(rp, 0, b, 2);
            FMat f{{1, 1, 1, 1}, {}, {}};
            SDL_PushGPUFragmentUniformData(cmd, 1, &f, sizeof f);
            VObj o{I4, {1, 1, 0, 0}};
            SDL_PushGPUVertexUniformData(cmd, 1, &o, sizeof o);
            SDL_DrawGPUIndexedPrimitives(rp, quad.count, nBits, quad.first, quad.offset, 0);
            if (mark) SDL_DrawGPUIndexedPrimitives(rp, ring.count, 1, ring.first, ring.offset, nBits + 90);
        }
        // 玻璃最后画，从远到近，先画背面再画正面
        if (!panes.empty()) {
            std::sort(panes.begin(), panes.end(), [&](const Draw *a, const Draw *b) { return length(a->center - g.eye) > length(b->center - g.eye); });
            bindScene(inst);
            cur = nullptr; dirty = true;
            for (auto *d : panes) for (auto *p : glass) draw(*d, p, I4);
        }
        SDL_EndGPURenderPass(rp);

        if (ask) { // 同样的东西再画一遍，不算光，只记每一点是什么。飘的小片、水珠、落点不记；玻璃也不记，查到的是它后面的东西
            SDL_GPUColorTargetInfo at[3] = {};
            for (int k = 0; k < 3; k++) { at[k].texture = ask[k]; at[k].clear_color = {-1, 0, 0, 0}; at[k].load_op = SDL_GPU_LOADOP_CLEAR; at[k].store_op = SDL_GPU_STOREOP_STORE; }
            dt.texture = ask[3];
            rp = SDL_BeginGPURenderPass(cmd, at, 3, &dt);
            bindScene(inst);
            auto put = [&](int id, const Tex &x, V4 color, float test, float cutAt, int side, const VObj &o) {
                SDL_BindGPUGraphicsPipeline(rp, what[side]);
                SDL_GPUTextureSamplerBinding b{x.t, x.s};
                SDL_BindGPUFragmentSamplers(rp, 0, &b, 1);
                V4 f[2] = {color, {(float)id, test, cutAt}};
                SDL_PushGPUFragmentUniformData(cmd, 0, f, sizeof f);
                SDL_PushGPUVertexUniformData(cmd, 1, &o, sizeof o);
            };
            for (int i : order) {
                const Draw &d = scene_->draws[i];
                const Material &m = scene_->materials[d.mat];
                if (d.attach == DROPS || m.transparent || !visible(d, fr)) continue;
                put(i, m.tex < 0 ? white : tex[m.tex], m.color, m.emissive.w, m.cut ? g.cut : 1e9f, m.side, {model(d.attach), uvOf(m)});
                SDL_DrawGPUIndexedPrimitives(rp, d.indexCount, d.instanceCount, d.firstIndex, d.vertexOffset, d.firstInstance);
            }
            put(-2, white, {1, 1, 1, 1}, 0, 1e9f, 0, {petM, {1, 1, 0, 0}});
            SDL_DrawGPUIndexedPrimitives(rp, petMesh.count, 1, petMesh.first, petMesh.offset, 0);
            { // 描边也算角色
                PetFrame pf{vp, view, proj, {(float)std::fmod(t, 3600.)}};
                PetObj po{petM, {.007f / petSize}};
                SDL_PushGPUVertexUniformData(cmd, 0, &pf, sizeof pf);
                SDL_PushGPUVertexUniformData(cmd, 1, &po, sizeof po);
                SDL_BindGPUGraphicsPipeline(rp, whatLine);
                SDL_DrawGPUIndexedPrimitives(rp, petMesh.count, 1, petMesh.first, petMesh.offset, 0);
            }
            SDL_EndGPURenderPass(rp);
        }
    }

    // ── 后期 ──
    Post u{};
    u.size = {(float)lowW, (float)lowH, (float)w, (float)h};
    u.par = {g.wide, g.focus, unit, (float)step};
    u.sun = {.30f, .97f};
    post(cmd, step ? compWhy : comp, ao, rt, sNearest, nullptr, &u);
    post(cmd, bright, half1, ao, sNearest, nullptr, &u);
    float hw = (float)halfW, hh = (float)halfH;
    for (float r : {1.2f, 3.4f}) {
        Post b = u;
        b.par = {r / hw, 0};
        post(cmd, blur, half2, half1, sLinear, nullptr, &b);
        b.par = {0, r / hh};
        post(cmd, blur, half1, half2, sLinear, nullptr, &b);
    }
    post(cmd, step ? finWhy : toFile ? finShot : finWin, out, ao, sLinear, half1, &u);
}

void Renderer::shot(const View &g, const std::string &path, const std::string &raw) {
    SDL_GPUTexture *pic = target(w, h, SHOT);
    auto *cmd = SDL_AcquireGPUCommandBuffer(dev);
    frame(g, cmd, pic, true);
    struct Get { SDL_GPUTexture *t; int w, h, bpp; SDL_GPUTransferBuffer *b; };
    Get gets[3] = {{pic, w, h, 4, nullptr}, {rt, lowW, lowH, 8, nullptr}, {ao, lowW, lowH, 8, nullptr}};
    int n = raw.empty() ? 1 : 3;
    auto *cp = SDL_BeginGPUCopyPass(cmd);
    for (int i = 0; i < n; i++) {
        auto &q = gets[i];
        SDL_GPUTransferBufferCreateInfo tc{SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD, Uint32(q.w * q.h * q.bpp), 0};
        q.b = check(SDL_CreateGPUTransferBuffer(dev, &tc), "截图缓冲");
        SDL_GPUTextureRegion r{};
        r.texture = q.t; r.w = q.w; r.h = q.h; r.d = 1;
        SDL_GPUTextureTransferInfo ti{q.b, 0, (Uint32)q.w, (Uint32)q.h};
        SDL_DownloadFromGPUTexture(cp, &r, &ti);
    }
    SDL_EndGPUCopyPass(cp);
    auto *fence = SDL_SubmitGPUCommandBufferAndAcquireFence(cmd);
    SDL_WaitForGPUFences(dev, true, &fence, 1);
    SDL_ReleaseGPUFence(dev, fence);
    for (int i = 0; i < n; i++) {
        auto &q = gets[i];
        void *p = SDL_MapGPUTransferBuffer(dev, q.b, false);
        if (i == 0) { SDL_Surface *s = SDL_CreateSurfaceFrom(w, h, SDL_PIXELFORMAT_RGBA32, p, w * 4); if (!SDL_SavePNG(s, path.c_str())) fail("截图存不了：" + path); SDL_DestroySurface(s); }
        else SDL_SaveFile((raw + (i == 1 ? ".raw.f16" : ".ao.f16")).c_str(), p, size_t(q.w) * q.h * q.bpp);
        SDL_UnmapGPUTransferBuffer(dev, q.b);
        SDL_ReleaseGPUTransferBuffer(dev, q.b);
    }
    SDL_ReleaseGPUTexture(dev, pic);
}

// ───── 角色的模型 ─────
#define CGLTF_IMPLEMENTATION
#include "cgltf.h"
static std::vector<Vertex> loadPet(const std::string &name, float height, std::vector<Uint32> &idx, float &size, float &low) {
    auto file = readFile(asset(name));
    cgltf_options opt{};
    cgltf_data *g = nullptr;
    if (cgltf_parse(&opt, file.data(), file.size(), &g) != cgltf_result_success || cgltf_load_buffers(&opt, g, nullptr) != cgltf_result_success) fail("角色的模型读不了：" + name);
    const cgltf_primitive &p = g->meshes[0].primitives[0];
    std::vector<Vertex> v(p.attributes[0].data->count);
    std::vector<V3> nr(v.size());
    for (size_t k = 0; k < p.attributes_count; k++) for (size_t i = 0; i < v.size(); i++) {
        float f[4] = {};
        cgltf_accessor_read_float(p.attributes[k].data, i, f, 4);
        if (p.attributes[k].type == cgltf_attribute_type_position) std::memcpy(v[i].pos, f, 12);
        if (p.attributes[k].type == cgltf_attribute_type_normal) nr[i] = {f[0], f[1], f[2]};
        if (p.attributes[k].type == cgltf_attribute_type_texcoord) std::memcpy(v[i].uv, f, 8);
    }
    idx.resize(p.indices->count);
    for (size_t i = 0; i < idx.size(); i++) idx[i] = (Uint32)cgltf_accessor_read_index(p.indices, i);
    cgltf_free(g);
    // 同一个位置的点共用平均法线，描边才不会裂开
    std::map<std::tuple<long, long, long>, V3> sum;
    auto key = [&](const Vertex &a) { return std::make_tuple(std::lround(a.pos[0] * 4e3f), std::lround(a.pos[1] * 4e3f), std::lround(a.pos[2] * 4e3f)); };
    for (size_t i = 0; i < v.size(); i++) { V3 &s = sum[key(v[i])]; s = s + nr[i]; }
    float hi = -1e9f;
    low = 1e9f;
    for (auto &a : v) { V3 n = normalize(sum[key(a)]); a.nrm[0] = (Sint16)std::lround(n.x * 32767); a.nrm[1] = (Sint16)std::lround(n.y * 32767); a.nrm[2] = (Sint16)std::lround(n.z * 32767); a.col[0] = a.col[1] = a.col[2] = 0x3c00; low = std::min(low, a.pos[1]); hi = std::max(hi, a.pos[1]); }
    size = height / (hi - low);
    return v;
}
