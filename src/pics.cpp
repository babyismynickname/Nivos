#include "pics.h"
#include <SDL3/SDL.h>
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>

SDL_Surface *loadPic(const std::string &path) {
    SDL_Surface *a = SDL_LoadPNG(path.c_str()), *b = a ? SDL_ConvertSurface(a, SDL_PIXELFORMAT_RGBA32) : nullptr;
    SDL_DestroySurface(a);
    return b;
}
// 和底图比，打一行结果；有变化时把变了的那块前后并排存成 名字.diff.png。回空的是没问题，否则是哪里不对
std::string comparePics(const std::string &dir, const std::string &name, float most) {
    std::string side = dir + "/" + name + ".diff.png";
    SDL_RemovePath(side.c_str()); // 上次的结果不留着，免得看错
    SDL_Surface *a = loadPic(dir + "/keep/" + name + ".png"), *b = loadPic(dir + "/" + name + ".png");
    std::string bad;
    char s[200];
    if (!a) bad = "没有底图，改之前先写 keep " + name;
    else if (!b) bad = "截图读不出来：" + name;
    else if (a->w != b->w || a->h != b->h) { std::snprintf(s, sizeof s, "大小不一样，底图 %dx%d，现在 %dx%d", a->w, a->h, b->w, b->h); bad = s; }
    else {
        int n = 0, top = 0, x0 = a->w, x1 = -1, y0 = a->h, y1 = -1, part[9] = {};
        for (int y = 0; y < a->h; y++) for (int x = 0; x < a->w; x++) {
            const Uint8 *p = (Uint8 *)a->pixels + y * a->pitch + x * 4, *q = (Uint8 *)b->pixels + y * b->pitch + x * 4;
            int d = std::max({std::abs(p[0] - q[0]), std::abs(p[1] - q[1]), std::abs(p[2] - q[2])});
            top = std::max(top, d);
            if (!d) continue; // 同一台电脑上同一份脚本截两次，一个点都不会差
            n++;
            part[y * 3 / a->h * 3 + x * 3 / a->w]++;
            x0 = std::min(x0, x); x1 = std::max(x1, x); y0 = std::min(y0, y); y1 = std::max(y1, y);
        }
        float share = n * 100.f / (a->w * a->h);
        if (!n) std::printf("diff %s 没变\n", name.c_str());
        else {
            static const char *where[] = {"左上", "正上", "右上", "左边", "正中", "右边", "左下", "正下", "右下"};
            int k = int(std::max_element(part, part + 9) - part);
            std::printf("diff %s 变了 %d 个点 %.3f%%，最大差 %d（满分 255）；右 %.2f 到 %.2f，下 %.2f 到 %.2f；%s最多，占 %d%%\n", name.c_str(), n, share, top,
                        x0 / (float)a->w, (x1 + 1) / (float)a->w, y0 / (float)a->h, (y1 + 1) / (float)a->h, where[k], int(part[k] * 100. / n));
            x0 = std::max(0, x0 - 8); y0 = std::max(0, y0 - 8); // 留一点边，看得出是哪里
            SDL_Rect r{x0, y0, std::min(a->w, x1 + 9) - x0, std::min(a->h, y1 + 9) - y0}, to{r.w + 4, 0, r.w, r.h};
            SDL_Surface *two = SDL_CreateSurface(r.w * 2 + 4, r.h, SDL_PIXELFORMAT_RGBA32);
            for (auto *i : {a, b}) SDL_SetSurfaceBlendMode(i, SDL_BLENDMODE_NONE);
            SDL_BlitSurface(a, &r, two, nullptr);
            SDL_BlitSurface(b, &r, two, &to);
            if (!SDL_SavePNG(two, side.c_str())) bad = "对比图存不了：" + side;
            SDL_DestroySurface(two);
        }
        if (most >= 0 && share > most) { std::snprintf(s, sizeof s, "画面变了 %.3f%%，超过了 %g%%", share, most); bad = s; }
    }
    SDL_DestroySurface(a);
    SDL_DestroySurface(b);
    return bad;
}

std::string sheetPics(const std::string &dir, const std::string &name, const std::vector<std::string> &from) {
    std::vector<SDL_Surface *> pics;
    std::string bad;
    for (auto &f : from) {
        SDL_Surface *p = loadPic(dir + "/" + f + ".png");
        if (!p) { bad = "截图读不出来：" + f; break; }
        pics.push_back(p);
        if (p->w != pics[0]->w || p->h != pics[0]->h) { bad = f + " 和 " + from[0] + " 不一样大，没法并排比"; break; }
    }
    if (bad.empty()) {
        const int n = (int)pics.size(), GAP = 6, w = pics[0]->w, h = pics[0]->h;
        int cols = 1;
        while (cols * cols < n) cols++;
        const int rows = (n + cols - 1) / cols;
        SDL_Surface *all = SDL_CreateSurface(cols * (w + GAP) - GAP, rows * (h + GAP) - GAP, SDL_PIXELFORMAT_RGBA32);
        SDL_Renderer *pen = all ? SDL_CreateSoftwareRenderer(all) : nullptr;
        if (!pen) bad = "拼不出来，图太大了";
        else {
            SDL_FillSurfaceRect(all, nullptr, SDL_MapSurfaceRGB(all, 255, 255, 255));
            const float k = std::max(2.f, SDL_floorf(h / 90.f)); // 自带的字一格 8 个点，按图的大小放大
            for (int i = 0; i < n; i++) {
                SDL_Rect to{i % cols * (w + GAP), i / cols * (h + GAP), w, h};
                SDL_SetSurfaceBlendMode(pics[i], SDL_BLENDMODE_NONE);
                SDL_BlitSurface(pics[i], nullptr, all, &to);
                std::string no = std::to_string(i + 1);
                SDL_SetRenderScale(pen, k, k);
                SDL_FRect box{to.x / k, to.y / k, no.size() * 8.f + 4, 12};
                SDL_SetRenderDrawColor(pen, 20, 20, 20, 255);
                SDL_RenderFillRect(pen, &box);
                SDL_SetRenderDrawColor(pen, 255, 255, 255, 255);
                SDL_RenderDebugText(pen, box.x + 2, box.y + 2, no.c_str());
            }
            SDL_RenderPresent(pen);
            SDL_DestroyRenderer(pen);
            if (!SDL_SavePNG(all, (dir + "/" + name + ".png").c_str())) bad = "拼好的图存不了：" + name;
            else {
                std::printf("sheet %s", name.c_str());
                for (int i = 0; i < n; i++) std::printf(" %d=%s", i + 1, from[i].c_str());
                std::printf("\n");
            }
        }
        SDL_DestroySurface(all);
    }
    for (auto *p : pics) SDL_DestroySurface(p);
    return bad;
}

std::string cropPic(const std::string &dir, const std::string &name, Area a, int &w, int &h) {
    SDL_Surface *p = loadPic(dir + "/" + name + ".png");
    if (!p) return "截图读不出来：" + name;
    SDL_Rect r{int(a.u0 * p->w), int(a.v0 * p->h), 0, 0};
    r.w = w = std::clamp(int(std::ceil(a.u1 * p->w)), r.x + 1, p->w) - r.x;
    r.h = h = std::clamp(int(std::ceil(a.v1 * p->h)), r.y + 1, p->h) - r.y;
    SDL_Surface *c = SDL_CreateSurface(r.w, r.h, SDL_PIXELFORMAT_RGBA32);
    SDL_SetSurfaceBlendMode(p, SDL_BLENDMODE_NONE);
    const bool ok = c && SDL_BlitSurface(p, &r, c, nullptr) && SDL_SavePNG(c, (dir + "/" + name + ".png").c_str());
    SDL_DestroySurface(p);
    SDL_DestroySurface(c);
    return ok ? "" : "图存不了：" + name;
}

std::string colorPic(const std::string &dir, const std::string &name, Area a) {
    SDL_Surface *p = loadPic(dir + "/" + name + ".png");
    if (!p) return "截图读不出来：" + name;
    const int x0 = int(a.u0 * p->w), y0 = int(a.v0 * p->h), x1 = std::clamp(int(a.u1 * p->w + .5f), x0 + 1, p->w), y1 = std::clamp(int(a.v1 * p->h + .5f), y0 + 1, p->h);
    double sum[3] = {};
    int light[256] = {}, n = (x1 - x0) * (y1 - y0);
    for (int y = y0; y < y1; y++) for (int x = x0; x < x1; x++) {
        const Uint8 *q = (Uint8 *)p->pixels + y * p->pitch + x * 4;
        for (int k = 0; k < 3; k++) sum[k] += q[k];
        light[(q[0] * 299 + q[1] * 587 + q[2] * 114) / 1000]++;
    }
    SDL_DestroySurface(p);
    auto at = [&](double share) { double c = 0; for (int i = 0; i < 256; i++) if ((c += light[i]) >= n * share) return i; return 255; };
    for (double &s : sum) s /= n;
    std::printf("color %s 平均 #%02x%02x%02x，蓝比红 %.2f，亮度 %d（最暗的 5%% 不到 %d，最亮的 5%% 超过 %d，满分 255）\n", name.c_str(), int(sum[0] + .5), int(sum[1] + .5), int(sum[2] + .5),
                sum[2] / std::max(sum[0], 1.), int(sum[0] * .299 + sum[1] * .587 + sum[2] * .114 + .5), at(.05), at(.95));
    return "";
}
