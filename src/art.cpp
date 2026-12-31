// 美术用的：查画面上是什么、导出贴图、临时换贴图
#include "render.h"
#include <cstdio>
#include <cstring>
#include <map>

std::vector<Renderer::Dot> Renderer::ask(const View &v) {
    const auto F = SDL_GPU_TEXTUREFORMAT_R32G32B32A32_FLOAT;
    SDL_GPUTexture *to[4] = {target(w, h, F), target(w, h, F), target(w, h, F), target(w, h, SDL_GPU_TEXTUREFORMAT_D32_FLOAT, true)}, *pic = target(w, h, SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM);
    auto *cmd = SDL_AcquireGPUCommandBuffer(dev);
    frame(v, cmd, pic, true, to);
    SDL_GPUTransferBuffer *back[3];
    auto *cp = SDL_BeginGPUCopyPass(cmd);
    for (int k = 0; k < 3; k++) {
        SDL_GPUTransferBufferCreateInfo c{SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD, Uint32(w * h * 16), 0};
        if (!(back[k] = SDL_CreateGPUTransferBuffer(dev, &c))) fail("显卡资源建不出来：查画面用的缓冲");
        SDL_GPUTextureRegion r{};
        r.texture = to[k]; r.w = w; r.h = h; r.d = 1;
        SDL_GPUTextureTransferInfo t{back[k], 0, (Uint32)w, (Uint32)h};
        SDL_DownloadFromGPUTexture(cp, &r, &t);
    }
    SDL_EndGPUCopyPass(cp);
    auto *fence = SDL_SubmitGPUCommandBufferAndAcquireFence(cmd);
    SDL_WaitForGPUFences(dev, true, &fence, 1);
    SDL_ReleaseGPUFence(dev, fence);
    std::vector<Dot> dots(size_t(w) * h);
    for (int k = 0; k < 3; k++) {
        auto *p = (const V4 *)SDL_MapGPUTransferBuffer(dev, back[k], false);
        for (size_t i = 0; i < dots.size(); i++) std::memcpy(&dots[i].draw + k * 4, p + i, 16);
        SDL_UnmapGPUTransferBuffer(dev, back[k]);
        SDL_ReleaseGPUTransferBuffer(dev, back[k]);
    }
    for (auto *t : {to[0], to[1], to[2], to[3], pic}) SDL_ReleaseGPUTexture(dev, t);
    return dots;
}

std::string Renderer::pick(const View &v, float right, float down) {
    auto dots = ask(v);
    const int x = std::min(int(right * w), w - 1), y = std::min(int(down * h), h - 1);
    const Dot &d = dots[size_t(y) * w + x];
    std::printf("pick %g %g ", right, down);
    if (d.draw == -1) { std::printf("什么都没有，是背景\n"); return ""; }
    if (d.draw == -2) { std::printf("是角色；在 %.2f %.2f %.2f\n", d.x, d.y, d.z); return ""; }
    const int mat = scene_->draws[(int)d.draw].mat, t = scene_->materials[mat].tex;
    if (t < 0) std::printf("没有贴图，只有颜色");
    else {
        const Tex &q = tex[t];
        std::printf("贴图 %d（%dx%d，这里是图上的 %d %d）", t, q.w, q.h, int((d.u - std::floor(d.u)) * q.w), q.h - 1 - int((d.v - std::floor(d.v)) * q.h));
        if (d.mx > 0 && d.my > 0) std::printf("，一整张盖 %.2f x %.2f 米，每米 %.0f x %.0f 点", d.mx, d.my, q.w / d.mx, q.h / d.my);
        int uses = 0;
        for (auto &e : scene_->draws) uses += scene_->materials[e.mat].tex == t;
        std::printf("，%d 块网格在用", uses);
    }
    std::printf("；底色 #%06x；材质 %d；在 %.2f %.2f %.2f\n", (unsigned)d.color, mat, d.x, d.y, d.z);
    const Origin *o = scene_->originOf((int)d.draw, (int)d.tri);
    std::printf("pick   来源：%s\n", o ? o->who.c_str() : scene_->originsWhy.empty() ? "没有记" : scene_->originsWhy.c_str());
    if (o && !o->code.empty()) std::printf("pick   代码：%s\n", o->code.c_str());
    return "";
}

std::string Renderer::pickArea(const View &v, Area a) {
    auto dots = ask(v);
    const int x0 = int(a.u0 * w), y0 = int(a.v0 * h), x1 = std::clamp(int(a.u1 * w + .5f), x0 + 1, w), y1 = std::clamp(int(a.v1 * h + .5f), y0 + 1, h);
    std::map<int, int> count; // 贴图几号 → 几个点；-1 只有颜色，-2 角色，-3 背景
    for (int y = y0; y < y1; y++) for (int x = x0; x < x1; x++) { int d = (int)dots[size_t(y) * w + x].draw; count[d >= 0 ? scene_->materials[scene_->draws[d].mat].tex : d == -2 ? -2 : -3]++; }
    std::vector<std::pair<int, int>> list;
    for (auto [t, n] : count) list.push_back({n, t});
    std::sort(list.rbegin(), list.rend());
    std::printf("pick %g %g 到 %g %g 有 %d 种\n", a.u0, a.v0, a.u1, a.v1, (int)list.size());
    const size_t most = 12;
    for (size_t i = 0; i < list.size() && i < most; i++) {
        auto [n, t] = list[i];
        std::printf("pick   %.1f%% ", n * 100. / ((x1 - x0) * (y1 - y0)));
        if (t >= 0) std::printf("贴图 %d（%dx%d）\n", t, tex[t].w, tex[t].h);
        else std::printf("%s\n", t == -1 ? "没有贴图，只有颜色" : t == -2 ? "角色" : "背景");
    }
    if (list.size() > most) std::printf("pick   还有 %d 种更少的没列\n", int(list.size() - most));
    return "";
}

std::string Renderer::find(const std::string &word) const {
    if (!scene_->originsWhy.empty()) return scene_->originsWhy;
    struct Spot { V3 at; int n; const Origin *from; };
    std::vector<Spot> spots; // 离得近的并成一处
    int total = 0;
    for (size_t k = 0; k < scene_->origins.size(); k++) {
        auto &o = scene_->origins[k];
        if (o.who.find(word) == std::string::npos && o.code.find(word) == std::string::npos) continue;
        const Draw &d = scene_->draws[o.draw];
        const bool last = k + 1 == scene_->origins.size() || scene_->origins[k + 1].draw != o.draw;
        const Uint32 from = d.firstIndex + o.first * 3, to = last ? d.firstIndex + d.indexCount : d.firstIndex + scene_->origins[k + 1].first * 3;
        V3 lo{1e9f, 1e9f, 1e9f}, hi = lo * -1;
        for (Uint32 i = from; i < to; i++) { const float *p = scene_->verts[d.vertexOffset + scene_->indices[i]].pos; lo = {std::min(lo.x, p[0]), std::min(lo.y, p[1]), std::min(lo.z, p[2])}; hi = {std::max(hi.x, p[0]), std::max(hi.y, p[1]), std::max(hi.z, p[2])}; }
        const V3 mid = (lo + hi) * .5f;
        for (Uint32 i = 0; i < d.instanceCount; i++) {
            const auto &m = scene_->instances[d.firstInstance + i].row;
            V3 at{m[0][0] * mid.x + m[0][1] * mid.y + m[0][2] * mid.z + m[0][3], m[1][0] * mid.x + m[1][1] * mid.y + m[1][2] * mid.z + m[1][3], m[2][0] * mid.x + m[2][1] * mid.y + m[2][2] * mid.z + m[2][3]};
            if (d.attach == SPIN) at = at + scene_->spin;
            if (d.attach == DROPS) at = at + V3{scene_->sprayX, 1.2f, scene_->sprayZ};
            total++;
            auto near_ = std::find_if(spots.begin(), spots.end(), [&](const Spot &s) { return std::hypot(s.at.x - at.x, s.at.z - at.z) < 4; });
            if (near_ == spots.end()) spots.push_back({at, 1, &o});
            else near_->n++;
        }
    }
    if (!total) return "来源里没有「" + word + "」";
    std::stable_sort(spots.begin(), spots.end(), [](auto &a, auto &b) { return a.n > b.n; });
    std::printf("find %s 有 %d 件，分在 %d 处（4 米内算一处）\n", word.c_str(), total, (int)spots.size());
    const size_t most = 10;
    for (size_t i = 0; i < spots.size() && i < most; i++) std::printf("find   %.2f %.2f %.2f 一带 %d 件：%s\n", spots[i].at.x, spots[i].at.y, spots[i].at.z, spots[i].n, spots[i].from->who.c_str());
    if (spots.size() > most) std::printf("find   还有 %d 处没列\n", int(spots.size() - most));
    return "";
}

// 场景包里的图是从最下面一行开始存的，存出来、换进去都翻一下，人看着是正的
std::string Renderer::saveTexture(int i, const std::string &path) {
    if (i < 0 || i >= (int)tex.size()) return "没有这张贴图，编号是 0 到 " + std::to_string((int)tex.size() - 1);
    auto &t = scene_->textures[i];
    SDL_Surface *s = SDL_LoadPNG_IO(SDL_IOFromConstMem(t.png, t.size), true);
    bool ok = s && SDL_FlipSurface(s, SDL_FLIP_VERTICAL) && SDL_SavePNG(s, path.c_str());
    SDL_DestroySurface(s);
    if (!ok) return "贴图存不了：" + path;
    std::printf("tex %d %dx%d，%s，%s -> %s\n", i, t.w, t.h, t.repeat ? "可以平铺" : "只铺一张", t.nearest ? "没有缩小版" : "有缩小版", path.c_str());
    return "";
}

std::string Renderer::swapTexture(int i, const std::string &path, float kx, float ky) {
    if (i < 0 || i >= (int)tex.size()) return "没有这张贴图，编号是 0 到 " + std::to_string((int)tex.size() - 1);
    if (!(kx > 0) || !(ky > 0)) return "横竖铺几遍要大于 0";
    SDL_Surface *s = loadPic(path);
    if (!s) return "图读不出来，要 png：" + path;
    if (s->w > 16384 || s->h > 16384) { SDL_DestroySurface(s); return "图太大，长宽最多 16384 个点：" + path; }
    SDL_FlipSurface(s, SDL_FLIP_VERTICAL);
    auto &from = scene_->textures[i];
    SDL_ReleaseGPUTexture(dev, tex[i].t);
    auto *cmd = SDL_AcquireGPUCommandBuffer(dev);
    const bool tiled = kx != 1 || ky != 1; // 要平铺就得用能重复的取样器
    upload(cmd, s, from.nearest && !tiled, from.repeat || tiled, tex[i]);
    SDL_SubmitGPUCommandBuffer(cmd);
    tex[i].kx = kx; tex[i].ky = ky;
    std::printf("tex %d 换成 %s（%dx%d），横铺 %g 遍，竖铺 %g 遍\n", i, path.c_str(), s->w, s->h, kx, ky);
    SDL_DestroySurface(s);
    return "";
}
