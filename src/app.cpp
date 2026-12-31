#include "app.h"
#include <cstdio>
#include <set>
#include <sstream>

// near 的回答：先说能不能走，再从近到远列障碍
static void look(const Nav &nav, V3 me, float x, float z, float reach) {
    static const char *why[] = {"能走", "能走，但从角色这里过不去", "不能走，在障碍里", "不能走，紧挨着障碍", "不能走，在能走的范围外面"};
    static const char *dir[] = {"东", "东南", "南", "西南", "西", "西北", "北", "东北"};
    Near n = nav.look(x, z, reach, me);
    std::printf("near %g %g %s", x, z, why[n.why]);
    if (!n.any) std::printf("；整个场景都没有能走的地方");
    else if (n.why != Near::OPEN) std::printf("；最近走得到的是 %.2f %.2f，差 %.1f 米", n.spot.x, n.spot.z, std::hypot(n.spot.x - x, n.spot.z - z));
    std::printf("；%g 米内有 %d 个障碍\n", reach, (int)n.blocks.size());
    const size_t most = 8;
    for (size_t i = 0; i < n.blocks.size() && i < most; i++) {
        auto &b = n.blocks[i];
        if (b.dist > 0) std::printf("near   %s %.1f 米：", dir[(int)std::lround(std::atan2(b.to.z, b.to.x) / (PI / 4)) & 7], b.dist);
        else std::printf("near   就在里面：");
        if (b.round) std::printf("圆 中心 %.2f %.2f 半径 %.2f\n", (b.box.x0 + b.box.x1) / 2, (b.box.z0 + b.box.z1) / 2, (b.box.x1 - b.box.x0) / 2);
        else std::printf("方 x %.2f 到 %.2f，z %.2f 到 %.2f\n", b.box.x0, b.box.x1, b.box.z0, b.box.z1);
    }
    if (n.blocks.size() > most) std::printf("near   还有 %d 个更远的没列\n", int(n.blocks.size() - most));
}

static SDL_Surface *loadPic(const std::string &path) {
    SDL_Surface *a = SDL_LoadPNG(path.c_str()), *b = a ? SDL_ConvertSurface(a, SDL_PIXELFORMAT_RGBA32) : nullptr;
    SDL_DestroySurface(a);
    return b;
}
// 和底图比，打一行结果；有变化时把变了的那块前后并排存成 名字.diff.png。回空的是没问题，否则是哪里不对
static std::string compare(const std::string &dir, const std::string &name, float most) {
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

// 自检：一行一条命令，# 开头是注释。有一条不对就返回 1，并打一行 FAIL。
//   at x z                    把角色放到某处，不画
//   go x z 秒 [x z]            走去这里，最多走这么多秒；卡进墙里算错；写了后面的 x z 就还要停在那里（差 0.05 以内）
//   click 右 下 秒 [x z]       点画面上的一点再走，右和下是占画面的几成（0 到 1）；其他和 go 一样
//   bench 帧数 [毫秒]          量画一张要多久；写了毫秒，中位数超过就算错
//   size 宽 高                 之后截图和 bench 的画面大小
//   shot 名字 时间 x z [raw]   截图；walkshot 名字 x z 秒；turn 名字 角度
//   near x z [米]              查这一点：能不能走、从角色这里走不走得到、周围几米内（不写是 6）有哪些障碍
//   keep 名字                  把这次截的图留作底图，以后的 diff 和它比
//   diff 名字 [百分比]         这次截的图和底图比：变了多少、在哪；写了百分比，超过就算错
static int runScript(const std::string &path, const std::string &outDir, App &g, Renderer &r) {
    auto f = readFile(path);
    std::stringstream in(std::string(f.begin(), f.end()));
    double t = 2;
    int row = 0, bad = 0;
    std::set<std::string> taken; // 这次截过的图：keep 和 diff 只认这些，免得拿到上次剩下的
    for (std::string line; std::getline(in, line);) {
        row++;
        std::stringstream s(line);
        std::string c, name, raw;
        s >> c;
        if (c.empty() || c[0] == '#') continue;
        if (c == "size") { int w, h; s >> w >> h; r.resize(w, h); }
        else if (c == "at") { float x, z; s >> x >> z; g.place(x, z); g.step(t, 0, true); }
        else if (c == "shot") {
            float x, z;
            s >> name >> t >> x >> z >> raw;
            g.place(x, z);
            g.step(t, 0, true);
            View v = g.view();
            r.shot(v, outDir + "/" + name + ".png", raw.empty() ? "" : outDir + "/" + name);
            taken.insert(name);
            std::printf("shot %s %d %d wide=%.4f cut=%.3f draws=%d shadow=%d\n", name.c_str(), r.lowW, r.lowH, v.wide, v.cut, r.stats.draws, r.stats.shadowDraws);
        } else if (c == "go" || c == "click") {
            float a, b, sec;
            s >> a >> b >> sec;
            Uint64 begin = SDL_GetTicksNS();
            if (c == "go") g.goTo(a, b); else g.click(a, b, r.w / (float)r.h);
            double think = (SDL_GetTicksNS() - begin) / 1e6, u = t;
            int n = 0, wall = 0;
            for (; n < sec * 60 && g.moving(); n++) { u += 1 / 60.; g.step(u, 1 / 60.f); wall += g.inSolid(); }
            V3 p = g.at();
            std::printf("%s %g %g -> %.2f %.2f %.1fs solid=%d think=%.1fms\n", c.c_str(), a, b, p.x, p.z, n / 60., wall, think);
            float wx, wz;
            if (wall) { bad++; std::printf("FAIL 第 %d 行：路上穿墙了，停在 %.2f %.2f\n", row, p.x, p.z); }
            else if (s >> wx >> wz && std::hypot(p.x - wx, p.z - wz) > .05f) { bad++; std::printf("FAIL 第 %d 行：应该走到 %.2f %.2f，实际停在 %.2f %.2f\n", row, wx, wz, p.x, p.z); }
        } else if (c == "walkshot") { // 边走边截一张
            float x, z, sec;
            s >> name >> x >> z >> sec;
            g.goTo(x, z);
            double u = t;
            for (int i = 0; i < sec * 60; i++) { u += 1 / 60.; g.step(u, 1 / 60.f); }
            r.shot(g.view(), outDir + "/" + name + ".png", "");
            taken.insert(name);
            std::printf("walkshot %s -> %.2f %.2f\n", name.c_str(), g.at().x, g.at().z);
        } else if (c == "turn") { // 转到某个朝向截一张：turn 名字 角度
            float deg;
            s >> name >> deg;
            g.face(deg * PI / 180);
            r.shot(g.view(), outDir + "/" + name + ".png", "");
            taken.insert(name);
        } else if (c == "near") {
            float x, z, reach;
            if (!(s >> x >> z)) { bad++; std::printf("FAIL 第 %d 行：near 后面要写 x z\n", row); continue; }
            if (!(s >> reach)) reach = 6;
            if (g.ground()) look(*g.ground(), g.at(), x, z, reach);
            else { bad++; std::printf("FAIL 第 %d 行：游戏没有交出寻路（App::ground），查不了\n", row); }
        } else if (c == "keep" || c == "diff") {
            float most = -1;
            s >> name;
            if (!(s >> most)) most = -1;
            std::string why;
            if (!taken.count(name)) why = "这份脚本前面还没截过 " + name;
            else if (c == "diff") why = compare(outDir, name, most);
            else if (!SDL_CreateDirectory((outDir + "/keep").c_str()) || !SDL_CopyFile((outDir + "/" + name + ".png").c_str(), (outDir + "/keep/" + name + ".png").c_str())) why = "底图存不了：" + name;
            else std::printf("keep %s\n", name.c_str());
            if (!why.empty()) { bad++; std::printf("FAIL 第 %d 行：%s\n", row, why.c_str()); }
        } else if (c == "bench") { // 边走边画，等显卡画完再画下一张，量的是整张画面的时间
            int n;
            double most = 0;
            s >> n >> most;
            SDL_GPUTextureCreateInfo tc{};
            tc.type = SDL_GPU_TEXTURETYPE_2D; tc.format = SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM; tc.usage = SDL_GPU_TEXTUREUSAGE_COLOR_TARGET; tc.width = r.w; tc.height = r.h; tc.layer_count_or_depth = 1; tc.num_levels = 1;
            auto *pic = SDL_CreateGPUTexture(r.dev, &tc);
            std::vector<double> ms;
            double cpu = 0;
            for (int i = 0; i < n; i++) {
                Uint64 a = SDL_GetTicksNS();
                t += 1 / 60.;
                if (i % 60 == 0) g.goTo(g.at().x + (i / 60 % 2 ? 4 : -4), g.at().z);
                g.step(t, 1 / 60.f);
                auto *cmd = SDL_AcquireGPUCommandBuffer(r.dev);
                r.frame(g.view(), cmd, pic, true);
                auto *fence = SDL_SubmitGPUCommandBufferAndAcquireFence(cmd);
                cpu += (SDL_GetTicksNS() - a) / 1e6;
                SDL_WaitForGPUFences(r.dev, true, &fence, 1);
                SDL_ReleaseGPUFence(r.dev, fence);
                ms.push_back((SDL_GetTicksNS() - a) / 1e6);
            }
            SDL_ReleaseGPUTexture(r.dev, pic);
            std::sort(ms.begin(), ms.end());
            std::printf("bench %dx%d n=%d median=%.2fms p99=%.2fms cpu=%.2fms draws=%d\n", r.w, r.h, n, ms[n / 2], ms[n * 99 / 100], cpu / n, r.stats.draws);
            if (most > 0 && ms[n / 2] > most) { bad++; std::printf("FAIL 第 %d 行：画一张要 %.2f 毫秒，超过了 %.2f\n", row, ms[n / 2], most); }
        } else { bad++; std::printf("FAIL 第 %d 行：不认识的命令 %s\n", row, c.c_str()); }
    }
    return bad ? 1 : 0;
}

SDL_Window *start(const char *title, int argc, char **argv, Args &args) {
    for (int i = 1; i < argc; i++) {
        std::string a = argv[i];
        auto next = [&] { return i + 1 < argc ? argv[++i] : ""; };
        if (a == "--fullscreen") args.full = true;
        else if (a == "--script") args.script = next();
        else if (a == "--out") args.out = next();
    }
    appName = title;
    headless = !args.script.empty();
    if (!SDL_Init(headless ? SDL_INIT_VIDEO : SDL_INIT_VIDEO | SDL_INIT_GAMEPAD)) fail("SDL 启动不了");
    if (headless) return nullptr;
    SDL_Rect room{0, 0, 1920, 1080};
    SDL_GetDisplayUsableBounds(SDL_GetPrimaryDisplay(), &room);
    bool fits = room.w > 1940 && room.h > 1120; // 高 1080 时一格正好占 2×2 个像素；屏幕放不下就最大化
    SDL_Window *win = SDL_CreateWindow(title, 1920, 1080, SDL_WINDOW_RESIZABLE | SDL_WINDOW_HIGH_PIXEL_DENSITY | (fits ? 0 : SDL_WINDOW_MAXIMIZED) | (args.full ? SDL_WINDOW_FULLSCREEN : 0));
    if (!win) fail("窗口打不开");
    return win;
}

int run(App &app, Renderer &r, SDL_Window *win, const Args &args) {
    if (!args.script.empty()) {
        r.resize(1920, 1080);
        std::printf("load %.2fs textures=%.0fMB\n", SDL_GetTicksNS() / 1e9, r.stats.textureMB);
        return runScript(args.script, args.out, app, r);
    }

    Uint64 t0 = SDL_GetTicksNS(), last = t0;
    double nextAim = 0, pressed = 0; // 按住时，下次重新找路的时间；什么时候按下的
    for (bool on = true; on;) {
        bool click = false;
        SDL_FPoint hit{};
        for (SDL_Event e; SDL_PollEvent(&e);) {
            if (e.type == SDL_EVENT_MOUSE_BUTTON_DOWN && e.button.button == SDL_BUTTON_LEFT) { click = true; hit = {e.button.x, e.button.y}; }
            if (e.type == SDL_EVENT_QUIT) on = false;
            if (e.type == SDL_EVENT_KEY_DOWN && !e.key.repeat) {
                if (e.key.key == SDLK_ESCAPE) on = false;
                if (e.key.key == SDLK_F11) SDL_SetWindowFullscreen(win, !(SDL_GetWindowFlags(win) & SDL_WINDOW_FULLSCREEN));
            }
        }
        auto *cmd = SDL_AcquireGPUCommandBuffer(r.dev);
        if (!cmd) fail("显卡没有响应");
        SDL_GPUTexture *screen = nullptr;
        Uint32 w = 0, h = 0;
        if (!SDL_WaitAndAcquireGPUSwapchainTexture(cmd, win, &screen, &w, &h)) fail("画面显示不了");
        Uint64 now = SDL_GetTicksNS();
        float dt = std::min(.1f, (now - last) / 1e9f);
        last = now;
        double t = (now - t0) / 1e9;
        float mx, my;
        bool down = SDL_GetMouseState(&mx, &my) & SDL_BUTTON_LMASK;
        if (click) { pressed = t; mx = hit.x; my = hit.y; } // 用按下那一刻的位置
        bool held = down && t - pressed > .25;              // 按久一点才算「跟着走」
        app.hold(held);
        if (click || (held && t >= nextAim)) {
            int ww, wh;
            SDL_GetWindowSize(win, &ww, &wh);
            if (ww > 0 && wh > 0) app.click(mx / ww, my / wh, ww / (float)wh);
            nextAim = t + .1;
        }
        app.step(t, std::max(dt, 1e-4f));
        if (screen && w && h) { r.resize(w, h); r.frame(app.view(), cmd, screen, false); }
        SDL_SubmitGPUCommandBuffer(cmd);
        if (!screen) SDL_Delay(50); // 最小化时歇着
    }
    SDL_Quit();
    return 0;
}
