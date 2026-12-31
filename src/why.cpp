// 一点的颜色是哪一步变的：贴图、光、影子、雾、调色。一步一步地画，每步读回来比
#include "render.h"
#include <cstdio>
#include <cstring>
#include <map>

static float unhalf(Uint16 h) {
    const int e = h >> 10 & 31, m = h & 1023;
    const float v = e ? std::ldexp(1 + m / 1024.f, e - 15) : std::ldexp(m / 1024.f, -14);
    return h >> 15 ? -v : v;
}

std::vector<V4> Renderer::stage(const View &v, int k, SDL_Rect r) {
    SDL_GPUTexture *pic = target(w, h, SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM);
    auto *cmd = SDL_AcquireGPUCommandBuffer(dev);
    step = k < 12 ? k : 0;
    frame(v, cmd, pic, true);
    step = 0;
    // 前六步在场景画布上，七、八步在加了雾的那张上：都比画面大几倍，颜色也还没转成屏幕上的
    const bool raw = k && k != 9 && k != 10;
    const int s = raw ? lowW / w : 1, W = r.w * s, H = r.h * s;
    SDL_GPUTransferBufferCreateInfo c{SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD, Uint32(W * H * (raw ? 8 : 4)), 0};
    auto *back = SDL_CreateGPUTransferBuffer(dev, &c);
    if (!back) fail("显卡资源建不出来：查颜色用的缓冲");
    SDL_GPUTextureRegion from{};
    from.texture = !raw ? pic : k < 7 || k == 12 ? rt : ao; from.x = r.x * s; from.y = r.y * s; from.w = W; from.h = H; from.d = 1;
    SDL_GPUTextureTransferInfo to{back, 0, (Uint32)W, (Uint32)H};
    auto *cp = SDL_BeginGPUCopyPass(cmd);
    SDL_DownloadFromGPUTexture(cp, &from, &to);
    SDL_EndGPUCopyPass(cp);
    auto *fence = SDL_SubmitGPUCommandBufferAndAcquireFence(cmd);
    SDL_WaitForGPUFences(dev, true, &fence, 1);
    SDL_ReleaseGPUFence(dev, fence);
    std::vector<V4> out(size_t(r.w) * r.h);
    const void *p = SDL_MapGPUTransferBuffer(dev, back, false);
    for (int y = 0; y < r.h; y++) for (int x = 0; x < r.w; x++) {
        float q[4] = {};
        if (!raw) for (int i = 0; i < 4; i++) q[i] = ((const Uint8 *)p)[(size_t(y) * W + x) * 4 + i];
        else {
            for (int dy = 0; dy < s; dy++) for (int dx = 0; dx < s; dx++) for (int i = 0; i < 4; i++) q[i] += unhalf(((const Uint16 *)p)[(size_t(y * s + dy) * W + x * s + dx) * 4 + i]) / (s * s);
            for (int i = 0; i < 3; i++) { const float l = std::clamp(q[i], 0.f, 1.f); q[i] = (l <= .0031308f ? l * 12.92f : 1.055f * std::pow(l, 1 / 2.4f) - .055f) * 255; }
        }
        out[size_t(y) * r.w + x] = {q[0], q[1], q[2], q[3]};
    }
    SDL_UnmapGPUTransferBuffer(dev, back);
    SDL_ReleaseGPUTransferBuffer(dev, back);
    SDL_ReleaseGPUTexture(dev, pic);
    return out;
}

std::string Renderer::why(const View &v, float u0, float v0, float u1, float v1) {
    const bool dot_ = u0 == u1 && v0 == v1;
    SDL_Rect r{std::min(int(u0 * w), w - 1), std::min(int(v0 * h), h - 1), 1, 1};
    if (!dot_) { r.w = std::clamp(int(u1 * w + .5f), r.x + 1, w) - r.x; r.h = std::clamp(int(v1 * h + .5f), r.y + 1, h) - r.y; }
    // 先认出是什么：几成是场景，最多的是哪一件。后面几步只算场景的点，太阳照到几成只算会受光的
    auto dots = ask(v);
    std::map<std::pair<int, int>, int> parts; // 第几块网格、第几件 → 几个点
    std::vector<char> kind(size_t(r.w) * r.h); // 0 角色和背景，1 自己发光的，2 会受光的
    int scene = 0, lit = 0, pets = 0;
    const int n = r.w * r.h;
    for (int y = 0; y < r.h; y++) for (int x = 0; x < r.w; x++) {
        const Dot &d = dots[size_t(r.y + y) * w + r.x + x];
        pets += d.draw == -2;
        if (d.draw < 0) continue;
        const bool takes = scene_->materials[scene_->draws[(int)d.draw].mat].lit;
        kind[size_t(y) * r.w + x] = takes ? 2 : 1;
        scene++; lit += takes;
        parts[{(int)d.draw, scene_->partAt((int)d.draw, (int)d.tri, (int)d.copy)}]++;
    }
    if (dot_) std::printf("why %g %g ", u0, v0); else std::printf("why %g %g 到 %g %g ", u0, v0, u1, v1);
    struct Tone { double r = 0, g = 0, b = 0, sun = 0, light = 0, tint = 0; };
    auto mean = [&](const std::vector<V4> &all, bool whole) {
        Tone t;
        for (size_t i = 0; i < all.size(); i++) {
            if (whole || kind[i]) { t.r += all[i].x; t.g += all[i].y; t.b += all[i].z; }
            if (kind[i] == 2) t.sun += all[i].w;
        }
        const double k = whole ? n : scene;
        t.r /= k; t.g /= k; t.b /= k; t.sun /= std::max(lit, 1);
        t.light = t.r * .299 + t.g * .587 + t.b * .114;
        t.tint = t.b / std::max(t.r, 1.);
        return t;
    };
    auto tell = [](const Tone &t) { std::printf("#%02x%02x%02x，亮度 %.0f，蓝比红 %.2f", int(t.r + .5), int(t.g + .5), int(t.b + .5), t.light, t.tint); };
    const auto real = stage(v, 0, r);
    std::printf("最后是 ");
    tell(mean(real, true));
    if (!scene) { std::printf("；%s\n", pets ? "是角色，它有自己的画法，不走这几步" : "是背景，后面什么都没有"); return ""; }
    const auto top = *std::max_element(parts.begin(), parts.end(), [](auto &a, auto &b) { return a.second < b.second; });
    const Material &m = scene_->materials[scene_->draws[top.first.first].mat];
    std::printf(m.tex < 0 ? "；没有贴图，只有颜色" : "；贴图 %d", m.tex);
    std::printf("；%s", top.first.second < 0 ? "来源没有记" : brief(scene_->parts()[top.first.second].by->who).c_str());
    if (!dot_) std::printf("占 %.0f%%", top.second * 100. / n);
    if (n > scene) std::printf("；%.0f%% 是角色和背景，下面几步不算它们", std::max(1., (n - scene) * 100. / n));
    std::printf("\n");

    static const char *names[] = {"", "贴图本来的颜色", "材质的颜色", "顶点的颜色", "光", "影子", "灯火和自己发的光", "墙角的暗边", "远处的雾", "虚化、泛光、光束", "调色和四角压暗", "前面的玻璃、水珠、飘的小片或落点", "旁边的玻璃、水珠带来的变化"};
    struct Move { const char *name; double light, tint; };
    std::vector<Move> moves;
    std::vector<V4> plain; // 第六步的画面，和照常画的比，看前面有没有隔着东西
    Tone was, own; // own：它自己的颜色，还没照光
    double facing = 1;
    bool first = true;
    for (int k = m.tex < 0 && dot_ ? 2 : 1; k <= 11; k++) {
        const char *say = names[k];
        const auto all = k == 11 ? real : stage(v, k, r);
        const Tone now = mean(all, false);
        if (k == 6) plain = all;
        if (k == 11) {
            const auto over = stage(v, 12, r);
            bool covered = false;
            for (size_t i = 0; i < over.size(); i++) covered |= kind[i] && std::max({std::fabs(over[i].x - plain[i].x), std::fabs(over[i].y - plain[i].y), std::fabs(over[i].z - plain[i].z)}) > 2;
            if (!covered) say = names[12];
        }
        if (k == 4) facing = now.sun;
        if (k < 4) own = now;
        if (first) { std::printf("why   %s ", say); tell(now); std::printf("\n"); was = now; first = false; continue; }
        if (std::max({std::fabs(now.r - was.r), std::fabs(now.g - was.g), std::fabs(now.b - was.b)}) < 1.5) continue; // 看不出来的不说
        std::printf("why   %s%s → ", k < 4 ? "乘上" : "", say);
        tell(now);
        const double d = now.light - was.light;
        if (std::fabs(d) >= 1) std::printf("（%s %.0f）", d > 0 ? "亮了" : "暗了", std::fabs(d));
        if (k == 4 && lit) { if (facing < .1) std::printf("：背着太阳，只有天光"); else if (facing > .9) std::printf("：朝着太阳"); else std::printf("：%.0f%% 朝着太阳", facing * 100); }
        if (k == 5 && facing > 0) std::printf("：%s%.0f%% 在影子里", facing < .9 ? "朝着太阳的面里，" : "", std::clamp(100 - now.sun / facing * 100, 0., 100.));
        std::printf("\n");
        if (k > 3) moves.push_back({say, d, now.tint - was.tint});
        was = now;
    }
    // 和它自己的颜色比，最后是亮了还是暗了、偏冷还是偏暖；主要怪往同一边推得最多的那一步
    const Tone last = mean(real, false);
    const double light = last.light - own.light, tint = last.tint - own.tint;
    const char *who = nullptr, *hue = nullptr;
    double most = 0, far_ = 0;
    for (auto &a : moves) {
        if (std::fabs(light) > 12 && a.light * light > 0 && std::fabs(a.light) > most) { most = std::fabs(a.light); who = a.name; }
        if (std::fabs(tint) > .04 && a.tint * tint > 0 && std::fabs(a.tint) > far_) { far_ = std::fabs(a.tint); hue = a.name; }
    }
    if (who || hue) {
        std::printf("why   比它自己的颜色");
        if (who) std::printf("%s，主要是%s", light > 0 ? "亮" : "暗", who);
        if (who && hue) std::printf("；");
        if (hue) std::printf("%s，主要是%s", tint > 0 ? "偏冷" : "偏暖", hue);
        std::printf("\n");
    }
    return "";
}
