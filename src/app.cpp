#include "app.h"
#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <set>
#include <sstream>
#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif

// 自检跑到一半崩了：说出是哪一行。前面几行的回答已经打出去了
static void crashed(unsigned long code) {
    if (scriptRow) std::printf("FAIL 第 %d 行：程序跑到这里崩了（%08lx）\n", scriptRow, code);
    else std::printf("FAIL 还没开始跑脚本，读场景和模型时就崩了（%08lx）\n", code);
    std::_Exit(3);
}
static void watchCrash() {
    std::setvbuf(stdout, nullptr, _IONBF, 0); // 打一句写一句，崩了也不丢
    std::signal(SIGABRT, [](int) { crashed(0); });
#ifdef _WIN32
    SetUnhandledExceptionFilter([](EXCEPTION_POINTERS *e) -> LONG { crashed(e->ExceptionRecord->ExceptionCode); return 0; });
#endif
}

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

// 走到看得见它的地方，截一张只有它的特写。角色留在那里，后面的 pick、list 用的还是整个画面
static std::string see(App &g, Renderer &r, double t, const std::string &dir, const std::string &name, const Target &what) {
    int partly;
    std::string why;
    auto ids = r.where().choose(what, partly, why);
    if (!why.empty()) return why;
    auto &scene = r.where();
    auto &all = scene.parts();
    if (std::all_of(ids.begin(), ids.end(), [&](int i) { auto &d = scene.draws[all[i].draw]; return d.attach == DROPS || scene.materials[d.mat].transparent; })) return "这是半透明的东西或者水珠，see、list、pick 都不算它，用 shot 看";
    // 离得近的并成一处，从件数多的看起
    std::vector<std::vector<int>> spots;
    for (int i : ids) {
        auto near_ = std::find_if(spots.begin(), spots.end(), [&](auto &s) { V3 d = all[s[0]].mid() - all[i].mid(); return what.ring || std::hypot(d.x, d.z) < 4; });
        if (near_ == spots.end()) spots.push_back({i});
        else near_->push_back(i);
    }
    std::stable_sort(spots.begin(), spots.end(), [](auto &a, auto &b) { return a.size() > b.size(); });

    const int W = r.w, H = r.h, sh = 180, sw = std::max(16, sh * W / H); // 找的时候用小图，数看得见几个点
    const V3 home = g.at();
    Renderer::Seen best;
    V3 stand;
    float top = 0, cx = 0, cz = 0;
    size_t at = 0, tries = 0;
    r.resize(sw, sh);
    // 占不到 1%、或者被画面边切掉的不算好，接着看后面几处，最后用最好的
    auto fine = [&] { return top > 0 && best.dots * 100 > sw * sh && best.box.u0 > 0 && best.box.v0 > 0 && best.box.u1 < 1 && best.box.v1 < 1; };
    for (; tries < spots.size() && tries < 6 && !fine(); tries++) {
        auto &want = spots[tries];
        const auto skin = r.spread(want);
        float x0 = 1e9f, x1 = -1e9f, z0 = 1e9f, z1 = -1e9f;
        for (int i : want) { x0 = std::min(x0, all[i].lo.x); x1 = std::max(x1, all[i].hi.x); z0 = std::min(z0, all[i].lo.z); z1 = std::max(z1, all[i].hi.z); }
        const V3 mid{(x0 + x1) / 2, 0, (z0 + z1) / 2}, side{std::clamp(home.x, x0, x1), 0, std::clamp(home.z, z0, z1)};
        const float had = top;
        std::vector<V3> tried;
        auto look = [&](V3 p) {
            if (g.ground()) {
                Near n = g.ground()->look(p.x, p.z, 0, home);
                if (!n.any || std::hypot(n.spot.x - p.x, n.spot.z - p.z) > 3) return;
                p = n.spot;
            }
            if (std::any_of(tried.begin(), tried.end(), [&](V3 q) { return std::hypot(q.x - p.x, q.z - p.z) < .5f; })) return;
            tried.push_back(p);
            g.place(p.x, p.z);
            g.step(t, 0, true);
            auto s = r.seen(g.view(), want, skin);
            // 点越多越好；出了画面的、偏在边上的、被挡着的往后排
            const float off = std::hypot((s.box.u0 + s.box.u1) / 2 - .5f, (s.box.v0 + s.box.v1) / 2 - .5f);
            const bool out = s.box.u0 <= 0 || s.box.v0 <= 0 || s.box.u1 >= 1 || s.box.v1 >= 1;
            const float score = s.dots * (1 - off) * (out ? .3f : 1.f) * (1 - .9f * s.hidden);
            if (score > top) { top = score; best = s; stand = p; cx = mid.x; cz = mid.z; at = tries; }
        };
        // 先每隔三米站一下，再在最好的那处旁边细找；都看不见就换密一点再找一遍
        auto round = [&](V3 c, float step) { for (float dz = -2 * step; dz <= 4 * step; dz += step) for (float dx = -2 * step; dx <= 2 * step; dx += step) look({c.x + dx, 0, c.z + dz}); };
        round(mid, 3);
        if (std::max(x1 - x0, z1 - z0) > 12) round(side, 3); // 很大的，也在离角色最近的那一边找
        if (std::hypot(home.x - mid.x, home.z - mid.z) < 20) look(home);
        if (!top) for (float dz = -7.5f; dz <= 13.5f; dz += 1.5f) for (float dx = -7.5f; dx <= 7.5f; dx += 1.5f) look({mid.x + dx, 0, mid.z + dz});
        if (const V3 c = stand; top > had) for (float dz : {-1.f, 0.f, 1.f}) for (float dx : {-1.f, 0.f, 1.f}) look({c.x + dx, 0, c.z + dz});
    }
    r.resize(W, H);
    if (!top) {
        g.place(home.x, home.z);
        g.step(t, 0, true);
        why = "站在附近走得到的地方都看不见它，不是被挡着就是太小";
        return spots.size() == 1 ? why : why + "。一共 " + std::to_string(spots.size()) + " 处，试了件数最多的 " + std::to_string(tries) + " 处，看别处在后面加 @ x z 米";
    }
    g.place(stand.x, stand.z);
    g.step(t, 0, true);
    // 四边留一点，裁下来长的一边 480 个点左右；画得不比游戏里细
    const float mu = (best.box.u1 - best.box.u0) * .1f + .01f, mv = (best.box.v1 - best.box.v0) * .1f + .01f;
    const Area cut{std::max(0.f, best.box.u0 - mu), std::max(0.f, best.box.v0 - mv), std::min(1.f, best.box.u1 + mu), std::min(1.f, best.box.v1 + mv)};
    const float shape = W / (float)H;
    const int h = std::min(std::clamp(int(480 / std::max((cut.u1 - cut.u0) * shape, cut.v1 - cut.v0)), 270, 1080), std::max(16, int(8000 / shape)));
    r.resize(std::max(16, int(h * shape + .5f)), h);
    r.shot(g.view(), dir + "/" + name + ".png", "");
    r.resize(W, H);
    int w2 = 0, h2 = 0;
    if (why = cropPic(dir, name, cut, w2, h2); !why.empty()) return why;
    std::printf("see %s %s 在 %.2f %.2f 一带", name.c_str(), brief(all[spots[at][0]].by->who).c_str(), cx, cz);
    if (spots.size() > 1) std::printf("（一共 %d 处，这是第 %d 处；看别处在后面加 @ x z 米）", (int)spots.size(), (int)at + 1);
    std::printf("；角色站在 %.2f %.2f；画面上 右 %.2f 到 %.2f 下 %.2f 到 %.2f，占 %.1f%%；图 %dx%d\n", stand.x, stand.z, best.box.u0, best.box.u1, best.box.v0, best.box.v1, best.dots * 100.f / (sw * sh), w2, h2);
    if (best.hidden > .03f) std::printf("see   被挡住 %.0f%%，主要是 %s\n", best.hidden * 100, best.who.c_str());
    return "";
}

// 藏掉、挪开的东西那里，有没有游戏自己加的圆障碍：那是写在代码里的，不会跟着动
static void tellRound(const std::string &c, const App &g, Rect r) {
    if (!g.ground()) return;
    for (auto &o : g.ground()->circles) if (o.x > r.x0 && o.x < r.x1 && o.z > r.z0 && o.z < r.z1) std::printf("%s   游戏另外加的圆障碍没动：中心 %.2f %.2f 半径 %.2f\n", c.c_str(), o.x, o.z, o.r);
}

// 每隔八米站一下，把走得到的地方的画面都收来。让替身去走，现在的画面不变
static std::vector<View> everywhere(App &me, Renderer &r, double t) {
    const auto twin = me.copy();
    App &g = twin ? *twin : me;
    std::vector<View> all;
    const V3 home = g.at();
    Rect in{1e9f, -1e9f, 1e9f, -1e9f};
    for (auto &q : r.where().walk) in = {std::min(in.x0, q.x0), std::max(in.x1, q.x1), std::min(in.z0, q.z0), std::max(in.z1, q.z1)};
    std::vector<V3> tried;
    if (g.ground()) for (float z = in.z0 + 2; z < in.z1; z += 8) for (float x = in.x0 + 2; x < in.x1; x += 8) {
        Near n = g.ground()->look(x, z, 0, home);
        if (!n.any || std::hypot(n.spot.x - x, n.spot.z - z) > 4 || std::any_of(tried.begin(), tried.end(), [&](V3 q) { return std::hypot(q.x - n.spot.x, q.z - n.spot.z) < 4; })) continue;
        tried.push_back(n.spot);
        g.place(n.spot.x, n.spot.z);
        g.step(t, 0, true);
        all.push_back(g.view());
    }
    if (!twin) { g.place(home.x, home.z); g.step(t, 0, true); }
    if (all.empty()) all.push_back(me.view());
    return all;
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
//   list [右 下 右2 下2]       现在画面上（或者一块里）有哪些东西，从大到小；每样写成能直接粘进下面几条的「东西」
//   find 东西                  都在哪（来源记在场景包旁边的 txt 里，pick 也会报）
//   see 名字 东西              自己找个看得见的地方站过去，截一张只有它的特写
//   hide 东西                  藏掉，只在这份脚本里有效，下面两条也是
//   move 东 上 南 转 东西       挪开这么多米，再绕自己的中心转这么多度
//   place 模型.glb x z 高 [转]  放一个模型进来，缩放到这么高（米），踩在地上
//   undo                       hide、move、place 过的都还原
//   sharp [几行]               走遍全场景，看得见的贴图哪些拉长了、太糊、太细，每种最多列几行（不写是 6）
//   uses 编号 或 东西          这张贴图用在哪；写东西就反过来，它用了哪些贴图
//   why 右 下 [右2 下2]        这一点（一块）的颜色是哪一步变的：贴图、光、影子、雾、调色
//   tex 编号 [图 [横 竖]]      只写编号：把这张贴图存成 png；写了图：换上去试（只在这份脚本里有效），横竖各多铺几遍
//   look [哪种光 颜色 [强弱]]   临时改光：sun、sky、ground、fill；什么都不写就列出现在的值
//   sheet 名字 图1 图2 …       这次截的几张拼成一张，标上 1、2、3
//   color 名字 [右 下 右2 下2] 量平均颜色、蓝红比、明暗
// 「东西」写来源里的几个字，后面可以加「@ x z 米」：只要整件都在这个圈里的；写「* @ x z 米」是圈里的全部
static int runScript(const Args &args, App &g, Renderer &r) {
    const std::string &outDir = args.out;
    auto f = readFile(args.script);
    if (f.size() > 2 && f[0] == 0xef && f[1] == 0xbb && f[2] == 0xbf) f.erase(f.begin(), f.begin() + 3); // 有的编辑器存的开头多三个字节
    std::stringstream in(std::string(f.begin(), f.end()));
    double t = 2;
    int bad = 0;
    std::set<std::string> taken; // 这次截过的图：keep 和 diff 只认这些，免得拿到上次剩下的
    for (std::string line; std::getline(in, line);) {
        scriptRow++;
        if (size_t at = line.find(" # "); at != line.npos) line.resize(at); // 写在命令后面的注释
        std::stringstream s(line);
        std::string c, name, why, file; // why：这一行哪里不对
        std::vector<float> n;
        s >> c;
        if (c.empty() || c[0] == '#') continue;
        auto nums = [&] { // 这一行剩下的都读成数；有一个不是数就回 false
            for (std::string w; s >> w;) { char *end; n.push_back(std::strtof(w.c_str(), &end)); if (*end || !std::isfinite(n.back())) return false; }
            return true;
        };
        auto count = [&](size_t least, size_t most) { return nums() && n.size() >= least && n.size() <= most; };
        auto picture = [&](const std::string &raw = "") { r.shot(g.view(), outDir + "/" + name + ".png", raw); taken.insert(name); };
        auto target = [&](Target &to) { // 剩下的读成「东西」
            std::getline(s >> std::ws, to.word);
            if (size_t at = to.word.rfind('@'); at != std::string::npos && (!at || to.word[at - 1] == ' ')) { // 文件名里的 @ 不算
                s.clear();
                s.str(to.word.substr(at + 1));
                to.word.resize(at);
                n.clear();
                if (!count(3, 3) || n[2] <= 0) { why = "@ 后面要写 x z 米"; return false; }
                to.ring = true; to.x = n[0]; to.z = n[1]; to.r = n[2];
            }
            while (!to.word.empty() && std::strchr(" \r\t", to.word.back())) to.word.pop_back();
            if (to.word.empty()) why = c + " 要写是哪样东西";
            else if (to.word == "*" && !to.ring) why = "* 后面要写 @ x z 米";
            return why.empty();
        };
        const char *WHERE = "位置写占画面的几成，0 到 1；一块要写左上角和右下角四个数";
        auto good = [&] { return n[0] >= 0 && n[1] >= 0 && n[2] <= 1 && n[3] <= 1 && n[0] < n[2] && n[1] < n[3]; };

        if (c == "size") {
            if (!count(2, 2) || std::min(n[0], n[1]) < 16 || std::max(n[0], n[1]) > 8192 || std::max(n[0], n[1]) > 16 * std::min(n[0], n[1])) why = "size 后面写宽和高，16 到 8192，长的不超过短的 16 倍";
            else r.resize((int)n[0], (int)n[1]);
        } else if (c == "at") {
            if (!count(2, 2)) why = "at 后面写 x z";
            else { g.place(n[0], n[1]); g.step(t, 0, true); }
        } else if (c == "shot") {
            std::string when, x, z, raw;
            s >> name >> when >> x >> z >> raw;
            char *end;
            t = std::strtod(when.c_str(), &end);
            const bool timed = !when.empty() && !*end && std::isfinite(t);
            s.clear();
            s.str(x + " " + z);
            if (!timed || !count(2, 2)) { t = timed ? t : 2; why = "shot 后面写名字、时间、x z"; }
            else {
                g.place(n[0], n[1]);
                g.step(t, 0, true);
                picture(raw.empty() ? "" : outDir + "/" + name);
                View v = g.view();
                std::printf("shot %s %d %d wide=%.4f cut=%.3f draws=%d shadow=%d\n", name.c_str(), r.lowW, r.lowH, v.wide, v.cut, r.stats.draws, r.stats.shadowDraws);
            }
        } else if (c == "go" || c == "click") {
            if (!count(3, 5) || n.size() == 4) why = c + (c == "go" ? " 后面写 x z 秒，再加应该停在哪的 x z 也行" : " 后面写右 下 秒，再加应该停在哪的 x z 也行");
            else {
                const float a = n[0], b = n[1];
                if (g.ground()) g.ground()->fresh(); // 先算好格子，下面量的只是找路
                Uint64 begin = SDL_GetTicksNS();
                if (c == "go") g.goTo(a, b); else g.click(a, b, r.w / (float)r.h);
                double think = (SDL_GetTicksNS() - begin) / 1e6, u = t;
                int k = 0, wall = 0;
                for (; k < n[2] * 60 && g.moving(); k++) { u += 1 / 60.; g.step(u, 1 / 60.f); wall += g.inSolid(); }
                V3 p = g.at();
                std::printf("%s %g %g -> %.2f %.2f %.1fs solid=%d think=%.1fms\n", c.c_str(), a, b, p.x, p.z, k / 60., wall, think);
                char say[120];
                if (wall) { std::snprintf(say, sizeof say, "路上穿墙了，停在 %.2f %.2f", p.x, p.z); why = say; }
                else if (n.size() == 5 && std::hypot(p.x - n[3], p.z - n[4]) > .05f) { std::snprintf(say, sizeof say, "应该走到 %.2f %.2f，实际停在 %.2f %.2f", n[3], n[4], p.x, p.z); why = say; }
            }
        } else if (c == "walkshot") { // 边走边截一张
            s >> name;
            if (!count(3, 3)) why = "walkshot 后面写名字、x z、秒";
            else {
                g.goTo(n[0], n[1]);
                double u = t;
                for (int i = 0; i < n[2] * 60; i++) { u += 1 / 60.; g.step(u, 1 / 60.f); }
                picture();
                std::printf("walkshot %s -> %.2f %.2f\n", name.c_str(), g.at().x, g.at().z);
            }
        } else if (c == "turn") { // 转到某个朝向截一张：turn 名字 角度
            s >> name;
            if (!count(1, 1)) why = "turn 后面写名字、角度";
            else { g.face(n[0] * PI / 180); picture(); }
        } else if (c == "near") {
            if (!count(2, 3)) why = "near 后面要写 x z，再加几米也行";
            else if (!g.ground()) why = "游戏没有交出寻路（App::ground），查不了";
            else tellNear(*g.ground(), g.at(), n[0], n[1], n.size() == 3 ? n[2] : 6);
        } else if (c == "scan") {
            const bool diff = line.find("diff") != std::string::npos;
            if (diff) s >> name;
            if (!count(0, diff ? 0 : 1) || (n.size() && n[0] < 1) || (diff && name != "diff")) why = "scan 后面只能写最多列几处，或者写 diff";
            else if (!g.ground()) why = "游戏没有交出寻路（App::ground），查不了";
            else if (diff && args.keep && !SDL_CreateDirectory((outDir + "/keep").c_str())) why = "建不了文件夹：" + outDir + "/keep";
            else why = tellScan(*g.ground(), g.at(), r.petTall(), n.empty() ? 12 : (size_t)n[0], diff ? outDir + "/keep/scan.txt" : "", diff && args.keep);
        } else if (c == "keep" || c == "diff") {
            s >> name;
            if (!count(0, c == "diff")) why = c == "diff" ? "diff 名字后面只能再写一个百分比" : "keep 后面只写名字";
            else if (!taken.count(name)) why = "这份脚本前面还没截过 " + name;
            else if (c == "diff" && !args.keep) why = comparePics(outDir, name, n.empty() ? -1 : n[0]);
            else if (!SDL_CreateDirectory((outDir + "/keep").c_str()) || !SDL_CopyFile((outDir + "/" + name + ".png").c_str(), (outDir + "/keep/" + name + ".png").c_str())) why = "底图存不了：" + name;
            else std::printf("keep %s\n", name.c_str());
        } else if (c == "bench") { // 边走边画，等显卡画完再画下一张，量的是整张画面的时间
            if (!count(1, 2) || n[0] < 1 || n[0] > 1e5f) why = "bench 后面写画几张，再加最多几毫秒也行";
            else {
                const int many = (int)n[0];
                const double most = n.size() == 2 ? n[1] : 0;
                SDL_GPUTextureCreateInfo tc{};
                tc.type = SDL_GPU_TEXTURETYPE_2D; tc.format = SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM; tc.usage = SDL_GPU_TEXTUREUSAGE_COLOR_TARGET; tc.width = r.w; tc.height = r.h; tc.layer_count_or_depth = 1; tc.num_levels = 1;
                auto *pic = SDL_CreateGPUTexture(r.dev, &tc);
                std::vector<double> ms;
                double cpu = 0;
                for (int i = 0; i < many; i++) {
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
                std::printf("bench %dx%d n=%d median=%.2fms p99=%.2fms cpu=%.2fms draws=%d\n", r.w, r.h, many, ms[many / 2], ms[many * 99 / 100], cpu / many, r.stats.draws);
                char say[80];
                if (most > 0 && ms[many / 2] > most) { std::snprintf(say, sizeof say, "画一张要 %.2f 毫秒，超过了 %.2f", ms[many / 2], most); why = say; }
            }
        } else if (c == "pick") {
            if (!nums()) why = WHERE;
            else if (n.size() == 2 && std::min(n[0], n[1]) >= 0 && std::max(n[0], n[1]) <= 1) why = r.pick(g.view(), n[0], n[1]);
            else if (n.size() == 4 && good()) why = r.pickArea(g.view(), {n[0], n[1], n[2], n[3]});
            else why = WHERE;
        } else if (c == "list") {
            if (!nums() || (n.size() && (n.size() != 4 || !good()))) why = WHERE;
            else why = r.list(g.view(), n.empty() ? Area{} : Area{n[0], n[1], n[2], n[3]});
        } else if (c == "sharp") {
            if (!count(0, 1) || (n.size() && n[0] < 1)) why = "sharp 后面只能写每种最多列几行";
            else why = r.sharp(everywhere(g, r, t), n.empty() ? 6 : (size_t)n[0]);
        } else if (c == "uses") {
            Target what;
            if (target(what)) {
                const bool number = what.word.find_first_not_of("0123456789", what.word.size() > 1 && what.word[0] == '-') == std::string::npos;
                if (number && what.ring) why = "贴图编号后面不能加圈";
                else why = number ? r.uses((int)std::clamp(std::strtoll(what.word.c_str(), nullptr, 10), -1ll, 1ll << 30)) : r.uses(what);
            }
        } else if (c == "why") {
            const bool read = nums();
            if (read && n.size() == 2) n = {n[0], n[1], n[0], n[1]};
            else if (!read || n.size() != 4 || !good()) n.clear();
            if (n.empty() || std::min(n[0], n[1]) < 0 || std::max(n[2], n[3]) > 1) why = WHERE;
            else why = r.why(g.view(), n[0], n[1], n[2], n[3]);
        } else if (c == "find" || c == "hide") {
            Target what;
            if (target(what)) why = c == "find" ? r.find(what) : r.hide(what);
            if (c == "hide" && why.empty()) tellRound(c, g, r.edited);
        } else if (c == "see") {
            Target what;
            s >> name;
            if (target(what)) { why = see(g, r, t, outDir, name, what); if (why.empty()) taken.insert(name); }
        } else if (c == "move") {
            Target what;
            float by[4];
            for (float &v : by) { std::string w; s >> w; char *end; v = std::strtof(w.c_str(), &end); if (w.empty() || *end || !std::isfinite(v)) why = "move 后面先写四个数：往东、往上、往南几米，转几度；再写是哪样东西"; }
            if (why.empty() && target(what)) { why = r.move(what, {by[0], by[1], by[2]}, by[3]); if (why.empty()) tellRound(c, g, r.edited); }
        } else if (c == "place") {
            s >> file;
            if (!count(3, 4) || n[2] <= 0) why = "place 后面写模型文件、x z、高几米，再加转几度也行";
            else why = r.place(file, n[0], n[1], n[2], n.size() == 4 ? n[3] : 0);
        } else if (c == "undo") why = count(0, 0) ? r.undo() : "undo 后面不用写别的";
        else if (c == "color") {
            s >> name;
            const bool read = nums();
            if (n.empty()) n = {0, 0, 1, 1};
            if (!taken.count(name)) why = "这份脚本前面还没截过 " + name;
            else if (!read || n.size() != 4 || !good()) why = WHERE;
            else why = colorPic(outDir, name, {n[0], n[1], n[2], n[3]});
        } else if (c == "tex") {
            int i = -1;
            std::string dump;
            if (s >> i) dump = "tex" + std::to_string(i);
            if (dump.empty()) why = "tex 后面要写贴图编号，用 pick 查";
            else if (!(s >> file)) why = taken.count(dump) ? dump + " 已经是截图的名字，截图换个名字" : r.saveTexture(i, outDir + "/" + dump + ".png");
            else if (!nums() || (n.size() && n.size() != 2)) why = "横竖铺几遍要写两个数";
            else why = r.swapTexture(i, file, n.empty() ? 1 : n[0], n.empty() ? 1 : n[1]);
        } else if (c == "look") {
            const std::pair<const char *, Look::Lamp *> all[] = {{"sun", &r.look.sun}, {"sky", &r.look.sky}, {"ground", &r.look.ground}, {"fill", &r.look.fill}};
            Look::Lamp *one = nullptr;
            std::string color;
            if (s >> name) {
                for (auto &[k, l] : all) if (name == k) one = l;
                s >> color;
                if (!one) why = "光只有 sun、sky、ground、fill 四种，没有 " + name;
                else if (color.size() != 6 || color.find_first_not_of("0123456789abcdefABCDEF") != std::string::npos) why = "颜色要写六位，像 ffe6c8";
                else if (!count(0, 1) || (n.size() && n[0] < 0)) why = "强弱要写一个不小于 0 的数";
                else { one->color = (unsigned)std::stoul(color, nullptr, 16); if (n.size()) one->power = n[0]; }
            }
            if (why.empty()) { std::printf("look"); for (auto &[k, l] : all) std::printf(" %s %06x %g", k, l->color, l->power); std::printf("\n"); }
        } else if (c == "sheet") {
            std::vector<std::string> from;
            s >> name;
            if (taken.count(name)) why = "sheet 后面先写一个新名字，" + name + " 已经是截图了";
            else SDL_RemovePath((outDir + "/" + name + ".png").c_str()); // 上次拼的不留着，免得看错
            for (std::string v; s >> v;) from.push_back(v);
            for (auto &v : from) if (!taken.count(v)) why = "这份脚本前面还没截过 " + v;
            if (from.size() < 2) why = "sheet 后面要写名字，再写至少两张图";
            if (why.empty()) why = sheetPics(outDir, name, from);
        } else why = "不认识的命令 " + c;
        if (!why.empty()) { bad++; std::printf("FAIL 第 %d 行：%s\n", scriptRow, why.c_str()); }
    }
    scriptRow = 0;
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
    if (headless) watchCrash();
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
