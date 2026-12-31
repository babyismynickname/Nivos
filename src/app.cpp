#include "app.h"
#include <cstdio>
#include <cstring>
#include <set>
#include <sstream>

// near 的回答：先说能不能走，再从近到远列障碍
static void tellNear(const Nav &nav, V3 me, float x, float z, float reach) {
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

// file：上次留的单子。keep：把这次的留下来；file 不空、keep 是假的：只说和上次比多了哪些、少了几处。回空的是没问题
static std::string tellScan(const Nav &nav, V3 me, float tall, size_t most, const std::string &file, bool keep) {
    static const char *what[] = {"看着挡路，其实能穿过去", "走不进去，可是什么都看不见", "能走，可是从角色这里过不去"};
    Scan s = nav.scan(me, tall);
    const std::vector<Scan::Spot> *all[] = {&s.through, &s.bare, &s.cut};
    auto line = [](const Scan::Spot &p) { std::printf("scan   %.2f %.2f 一带 %.2f 平方米%s%s\n", p.at.x, p.at.z, p.size, p.from ? "：" : "", p.from ? p.from->who.c_str() : ""); };
    if (keep) {
        std::string text;
        char row[80];
        for (int k = 0; k < 3; k++) for (auto &p : *all[k]) { std::snprintf(row, sizeof row, "%d %.2f %.2f\n", k, p.at.x, p.at.z); text += row; }
        if (!SDL_SaveFile(file.c_str(), text.data(), text.size())) return "单子存不了：" + file;
        std::printf("keep scan（%d、%d、%d 处）\n", (int)s.through.size(), (int)s.bare.size(), (int)s.cut.size());
    } else if (!file.empty()) {
        if (!SDL_GetPathInfo(file.c_str(), nullptr)) return "没有留过单子，改之前先带 keep 跑一次";
        auto f = readFile(file);
        std::stringstream in(std::string(f.begin(), f.end()));
        struct Old { int k; float x, z; bool still; };
        std::vector<Old> old;
        for (Old o{}; in >> o.k >> o.x >> o.z;) old.push_back(o);
        int fresh = 0;
        for (int k = 0; k < 3; k++) for (auto &p : *all[k]) {
            Old *same = nullptr;
            for (auto &o : old) if (o.k == k && std::hypot(o.x - p.at.x, o.z - p.at.z) < .5f) same = &o;
            if (same) { same->still = true; continue; }
            if (!fresh++) std::printf("scan 比上次多出来的：\n");
            std::printf("scan  %s\n", what[k]);
            line(p);
        }
        const int gone = (int)std::count_if(old.begin(), old.end(), [](auto &o) { return !o.still; });
        if (fresh || gone) std::printf("scan 和上次比，多了 %d 处，少了 %d 处\n", fresh, gone);
        else std::printf("scan 和上次一样\n");
    } else for (int k = 0; k < 3; k++) {
        std::printf("scan %s：%d 处\n", what[k], (int)all[k]->size());
        for (size_t i = 0; i < all[k]->size() && i < most; i++) line((*all[k])[i]);
        if (all[k]->size() > most) std::printf("scan   还有 %d 处更小的没列，要看就写 scan %d\n", int(all[k]->size() - most), (int)all[k]->size());
    }
    return "";
}

// 自检：一行一条命令，# 开头是注释。有一条不对就返回 1，并打一行 FAIL。
//   at x z                    把角色放到某处，不画
//   go x z 秒 [x z]            走去这里，最多走这么多秒；卡进墙里算错；写了后面的 x z 就还要停在那里（差 0.05 以内）
//   click 右 下 秒 [x z]       点画面上的一点再走，右和下是占画面的几成（0 到 1）；其他和 go 一样
//   bench 帧数 [毫秒]          量画一张要多久；写了毫秒，中位数超过就算错
//   size 宽 高                 之后截图和 bench 的画面大小
//   shot 名字 时间 x z [raw]   截图；walkshot 名字 x z 秒；turn 名字 角度
//   near x z [米]              查这一点：能不能走、从角色这里走不走得到、周围几米内（不写是 6）有哪些障碍
//   scan [几处]                查整个场景：能穿过去的东西、看不见的墙、过不去的空地，每种从大到小最多列几处（不写是 12）
//   scan diff                  只说和上次留的单子比多了哪些；带 --keep 跑时是留单子
//   keep 名字                  把这次截的图留作底图，以后的 diff 和它比
//   diff 名字 [百分比]         这次截的图和底图比：变了多少、在哪；写了百分比，超过就算错。带 --keep 跑时当 keep 用
//   pick 右 下 [右2 下2]       现在画面上的这一点是哪张贴图、多大、在哪；写了四个数就是一块，列出里面的贴图各占多少
//   find 文字                  来源里有这几个字的东西都在哪（来源记在场景包旁边的 txt 里，pick 也会报）
//   tex 编号 [图 [横 竖]]      只写编号：把这张贴图存成 png；写了图：换上去试（只在这份脚本里有效），横竖各多铺几遍
//   look [哪种光 颜色 [强弱]]   临时改光：sun、sky、ground、fill；什么都不写就列出现在的值
//   sheet 名字 图1 图2 …       这次截的几张拼成一张，标上 1、2、3
//   color 名字 [右 下 右2 下2] 量平均颜色、蓝红比、明暗
static int runScript(const Args &args, App &g, Renderer &r) {
    const std::string &outDir = args.out;
    auto f = readFile(args.script);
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
        auto nums = [&](std::vector<float> &n) { // 这一行剩下的都读成数；有一个不是数就回 false
            for (std::string w; s >> w;) { char *end; n.push_back(std::strtof(w.c_str(), &end)); if (*end || !std::isfinite(n.back())) return false; }
            return true;
        };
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
            std::vector<float> n;
            if (!nums(n) || n.size() < 2 || n.size() > 3) { bad++; std::printf("FAIL 第 %d 行：near 后面要写 x z，再加几米也行\n", row); continue; }
            if (g.ground()) tellNear(*g.ground(), g.at(), n[0], n[1], n.size() == 3 ? n[2] : 6);
            else { bad++; std::printf("FAIL 第 %d 行：游戏没有交出寻路（App::ground），查不了\n", row); }
        } else if (c == "scan") {
            std::vector<float> n;
            std::string why;
            const bool diff = line.find("diff") != std::string::npos;
            if (diff) s >> name;
            if (!nums(n) || n.size() > (diff ? 0u : 1u) || (n.size() && n[0] < 1) || (diff && name != "diff")) why = "scan 后面只能写最多列几处，或者写 diff";
            else if (!g.ground()) why = "游戏没有交出寻路（App::ground），查不了";
            else if (diff && args.keep && !SDL_CreateDirectory((outDir + "/keep").c_str())) why = "建不了文件夹：" + outDir + "/keep";
            else why = tellScan(*g.ground(), g.at(), r.petTall(), n.empty() ? 12 : (size_t)n[0], diff ? outDir + "/keep/scan.txt" : "", diff && args.keep);
            if (!why.empty()) { bad++; std::printf("FAIL 第 %d 行：%s\n", row, why.c_str()); }
        } else if (c == "keep" || c == "diff") {
            std::vector<float> n;
            std::string why;
            s >> name;
            if (!nums(n) || n.size() > (c == "diff")) why = c == "diff" ? "diff 名字后面只能再写一个百分比" : "keep 后面只写名字";
            else if (!taken.count(name)) why = "这份脚本前面还没截过 " + name;
            else if (c == "diff" && !args.keep) why = comparePics(outDir, name, n.empty() ? -1 : n[0]);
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
        } else if (c == "pick" || c == "color" || c == "tex" || c == "look" || c == "sheet" || c == "find") {
            std::string why, file;
            std::vector<float> n;
            const char *WHERE = "位置写占画面的几成，0 到 1；一块要写左上角和右下角四个数";
            auto good = [](const std::vector<float> &n) { return n[0] >= 0 && n[1] >= 0 && n[2] <= 1 && n[3] <= 1 && n[0] < n[2] && n[1] < n[3]; };
            if (c == "pick") {
                if (!nums(n)) why = WHERE;
                else if (n.size() == 2 && std::min(n[0], n[1]) >= 0 && std::max(n[0], n[1]) <= 1) why = r.pick(g.view(), n[0], n[1]);
                else if (n.size() == 4 && good(n)) why = r.pickArea(g.view(), {n[0], n[1], n[2], n[3]});
                else why = WHERE;
            } else if (c == "find") {
                std::getline(s >> std::ws, file);
                while (!file.empty() && std::strchr(" \r", file.back())) file.pop_back();
                why = file.empty() ? "find 后面要写找什么" : r.find(file);
            } else if (c == "color") {
                s >> name;
                const bool read = nums(n);
                if (n.empty()) n = {0, 0, 1, 1};
                if (!taken.count(name)) why = "这份脚本前面还没截过 " + name;
                else if (!read || n.size() != 4 || !good(n)) why = WHERE;
                else why = colorPic(outDir, name, {n[0], n[1], n[2], n[3]});
            } else if (c == "tex") {
                int i = -1;
                std::string dump;
                if (s >> i) dump = "tex" + std::to_string(i);
                if (dump.empty()) why = "tex 后面要写贴图编号，用 pick 查";
                else if (!(s >> file)) why = taken.count(dump) ? dump + " 已经是截图的名字，截图换个名字" : r.saveTexture(i, outDir + "/" + dump + ".png");
                else if (!nums(n) || (n.size() && n.size() != 2)) why = "横竖铺几遍要写两个数";
                else why = r.swapTexture(i, file, n.empty() ? 1 : n[0], n.empty() ? 1 : n[1]);
            } else if (c == "look") {
                const std::pair<const char *, Look::Lamp *> all[] = {{"sun", &r.look.sun}, {"sky", &r.look.sky}, {"ground", &r.look.ground}, {"fill", &r.look.fill}};
                Look::Lamp *one = nullptr;
                std::string color;
                if (s >> name) {
                    for (auto &[n, l] : all) if (name == n) one = l;
                    s >> color;
                    if (!one) why = "光只有 sun、sky、ground、fill 四种，没有 " + name;
                    else if (color.size() != 6 || color.find_first_not_of("0123456789abcdefABCDEF") != std::string::npos) why = "颜色要写六位，像 ffe6c8";
                    else if (!nums(n) || n.size() > 1 || (n.size() && n[0] < 0)) why = "强弱要写一个不小于 0 的数";
                    else { one->color = (unsigned)std::stoul(color, nullptr, 16); if (n.size()) one->power = n[0]; }
                }
                if (why.empty()) { std::printf("look"); for (auto &[n, l] : all) std::printf(" %s %06x %g", n, l->color, l->power); std::printf("\n"); }
            } else {
                std::vector<std::string> from;
                s >> name;
                if (taken.count(name)) why = "sheet 后面先写一个新名字，" + name + " 已经是截图了";
                else SDL_RemovePath((outDir + "/" + name + ".png").c_str()); // 上次拼的不留着，免得看错
                for (std::string v; s >> v;) from.push_back(v);
                for (auto &v : from) if (!taken.count(v)) why = "这份脚本前面还没截过 " + v;
                if (from.size() < 2) why = "sheet 后面要写名字，再写至少两张图";
                if (why.empty()) why = sheetPics(outDir, name, from);
            }
            if (!why.empty()) { bad++; std::printf("FAIL 第 %d 行：%s\n", row, why.c_str()); }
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
        else if (a == "--keep") args.keep = true;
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
        return runScript(args, app, r);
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
