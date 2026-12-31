// 看清画面里有哪些东西，临时藏掉、挪开、放模型进来。改的是内存里的场景，下次画之前整个重传给显卡
#include "model.h"
#include "render.h"
#include <cstdio>
#include <map>
#include <set>

// 写成能直接粘进 hide、move、see 的样子：来源 @ x z 米。Scene::choose 认得这种写法，只会选中这一样
static float tidy(float v, float least = .005f) { return std::fabs(v) < least ? 0 : v; } // 打出来不要「-0.00」
static std::string name(const std::string &who, V3 lo, V3 hi) {
    char s[80];
    std::snprintf(s, sizeof s, " @ %.2f %.2f %.1f", tidy((lo.x + hi.x) / 2), tidy((lo.z + hi.z) / 2), std::ceil(std::hypot(hi.x - lo.x, hi.z - lo.z) * 5 + .2f) / 10);
    return brief(who) + s;
}
static void box(const std::vector<Part> &all, const std::vector<int> &ids, V3 &lo, V3 &hi) {
    lo = {1e9f, 1e9f, 1e9f};
    hi = lo * -1;
    for (int i : ids) { auto &p = all[i]; lo = {std::min(lo.x, p.lo.x), std::min(lo.y, p.lo.y), std::min(lo.z, p.lo.z)}; hi = {std::max(hi.x, p.hi.x), std::max(hi.y, p.hi.y), std::max(hi.z, p.hi.z)}; }
}

std::string Renderer::list(const View &v, Area a) {
    if (!scene_->originsWhy.empty()) return scene_->originsWhy;
    auto dots = ask(v);
    auto &things = scene_->things();
    const int x0 = int(a.u0 * w), y0 = int(a.v0 * h), x1 = std::clamp(int(a.u1 * w + .5f), x0 + 1, w), y1 = std::clamp(int(a.v1 * h + .5f), y0 + 1, h);
    struct Row { int n = 0, x0 = 1 << 30, y0 = 1 << 30, x1 = -1, y1 = -1; };
    std::map<int, Row> rows; // 哪样东西；-1 没有来源，-2 角色，-3 背景
    for (int y = y0; y < y1; y++) for (int x = x0; x < x1; x++) {
        const Dot &d = dots[size_t(y) * w + x];
        const int part = d.draw >= 0 ? scene_->partAt((int)d.draw, (int)d.tri, (int)d.copy) : -1;
        Row &r = rows[d.draw == -1 ? -3 : d.draw == -2 ? -2 : part < 0 ? -1 : scene_->thingOf(part)];
        r.n++;
        r.x0 = std::min(r.x0, x); r.y0 = std::min(r.y0, y); r.x1 = std::max(r.x1, x); r.y1 = std::max(r.y1, y);
    }
    std::vector<std::pair<int, Row>> all(rows.begin(), rows.end());
    std::stable_sort(all.begin(), all.end(), [](auto &a, auto &b) { return a.second.n > b.second.n; });
    std::printf("list %g %g 到 %g %g 有 %d 样东西\n", a.u0, a.v0, a.u1, a.v1, (int)all.size());
    const size_t most = 12;
    for (size_t i = 0; i < all.size() && i < most; i++) {
        auto &[t, r] = all[i];
        std::printf("list   %.1f%% 右 %.2f 到 %.2f 下 %.2f 到 %.2f：", r.n * 100. / ((x1 - x0) * (y1 - y0)), r.x0 / (float)w, (r.x1 + 1) / (float)w, r.y0 / (float)h, (r.y1 + 1) / (float)h);
        if (t >= 0) std::printf("%s，高 %.1f 到 %.1f\n", name(things[t].name, things[t].lo, things[t].hi).c_str(), tidy(things[t].lo.y, .05f), tidy(things[t].hi.y, .05f));
        else std::printf("%s\n", t == -1 ? "来源没有记" : t == -2 ? "角色" : "背景");
    }
    if (all.size() > most) std::printf("list   还有 %d 样更小的没列\n", int(all.size() - most));
    return "";
}

std::vector<V3> Renderer::spread(const std::vector<int> &want) const {
    std::vector<V3> all;
    for (int i : want) {
        const Part &p = scene_->parts()[i];
        const Draw &d = scene_->draws[p.draw];
        if (d.attach != STATIC) continue; // 会转的说不准现在在哪
        const auto &m = scene_->instances[d.firstInstance + p.copy].row;
        for (Uint32 k = p.from; k < p.to; k += 3) {
            V3 q[3];
            for (int c = 0; c < 3; c++) {
                const float *o = scene_->verts[d.vertexOffset + scene_->indices[k + c]].pos;
                q[c] = {m[0][0] * o[0] + m[0][1] * o[1] + m[0][2] * o[2] + m[0][3], m[1][0] * o[0] + m[1][1] * o[1] + m[1][2] * o[2] + m[1][3], m[2][0] * o[0] + m[2][1] * o[1] + m[2][2] * o[2] + m[2][3]};
            }
            const V3 e = q[1] - q[0], f = q[2] - q[0];
            const int n = std::max(1, (int)std::ceil(std::max({length(e), length(f), length(f - e)}) / .1f));
            for (int u = 0; u < n; u++) for (int s = 0; u + s < n; s++) all.push_back(q[0] + e * ((u + .33f) / n) + f * ((s + .33f) / n));
        }
    }
    const size_t step = all.size() / 4000 + 1; // 太多了隔几个取一个
    size_t n = 0;
    for (size_t i = 0; i < all.size(); i += step) all[n++] = all[i];
    all.resize(n);
    return all;
}

Renderer::Seen Renderer::seen(const View &v, const std::vector<int> &want, const std::vector<V3> &skin) {
    auto dots = ask(v);
    std::vector<char> mine(scene_->parts().size());
    for (int i : want) mine[i] = 1;
    std::vector<int> part(dots.size());
    Seen s;
    int x0 = w, y0 = h, x1 = -1, y1 = -1;
    for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) {
        const size_t i = size_t(y) * w + x;
        part[i] = dots[i].draw >= 0 ? scene_->partAt((int)dots[i].draw, (int)dots[i].tri, (int)dots[i].copy) : (int)dots[i].draw - 1;
        if (part[i] < 0 || !mine[part[i]]) continue;
        s.dots++;
        x0 = std::min(x0, x); y0 = std::min(y0, y); x1 = std::max(x1, x); y1 = std::max(y1, y);
    }
    if (!s.dots) return s;
    s.box = {x0 / (float)w, y0 / (float)h, (x1 + 1) / (float)w, (y1 + 1) / (float)h};
    // 被挡住多少：表面上的点投到画面上，那里画的是别的东西、又离镜头更近，就是被挡了。背面被自己挡着的不算
    const Mat vp = proj() * lookAt(v.eye, v.target);
    std::map<int, int> front; // 哪样东西挡了几个点；-1 来源没有记，-3 是角色
    int open = 0, shut = 0;
    for (V3 q : skin) {
        const V4 c = mul(vp, q);
        if (c.w <= 0) continue;
        const int x = (int)std::floor((c.x / c.w * .5f + .5f) * w), y = (int)std::floor((.5f - c.y / c.w * .5f) * h);
        if (x < 0 || y < 0 || x >= w || y >= h) continue;
        const size_t i = size_t(y) * w + x;
        if (part[i] >= 0 && mine[part[i]]) { open++; continue; }
        const Dot &d = dots[i];
        if (part[i] == -2 || length(V3{d.x, d.y, d.z} - v.eye) > length(q - v.eye) - .1f) continue;
        shut++;
        front[part[i] < 0 ? part[i] : scene_->thingOf(part[i])]++;
    }
    if (open + shut) s.hidden = shut / float(open + shut);
    int most = 0;
    for (auto [t, n] : front) if (n > most) { most = n; auto &all = scene_->things(); s.who = t == -3 ? "角色" : t < 0 ? "来源没有记的东西" : name(all[t].name, all[t].lo, all[t].hi); }
    return s;
}

// 这个框里还有哪些别的东西，从多到少最多 4 样。把三角形每隔几厘米点一下，看落没落在框里
std::string Renderer::around(const std::vector<int> &skip, V3 lo, V3 hi) const {
    auto &all = scene_->parts();
    std::vector<char> mine(all.size());
    for (int i : skip) mine[i] = 1;
    std::map<int, int> count;
    for (int i = 0; i < (int)all.size(); i++) {
        const Part &p = all[i];
        if (mine[i] || p.gone || p.hi.x < lo.x || p.lo.x > hi.x || p.hi.y < lo.y || p.lo.y > hi.y || p.hi.z < lo.z || p.lo.z > hi.z) continue;
        const Draw &d = scene_->draws[p.draw];
        if (d.attach != STATIC) continue;
        const auto &m = scene_->instances[d.firstInstance + p.copy].row;
        for (Uint32 k = p.from; k < p.to; k += 3) {
            V3 q[3], a{1e9f, 1e9f, 1e9f}, b = a * -1;
            for (int c = 0; c < 3; c++) {
                const float *o = scene_->verts[d.vertexOffset + scene_->indices[k + c]].pos;
                q[c] = {m[0][0] * o[0] + m[0][1] * o[1] + m[0][2] * o[2] + m[0][3], m[1][0] * o[0] + m[1][1] * o[1] + m[1][2] * o[2] + m[1][3], m[2][0] * o[0] + m[2][1] * o[1] + m[2][2] * o[2] + m[2][3]};
                a = {std::min(a.x, q[c].x), std::min(a.y, q[c].y), std::min(a.z, q[c].z)}; b = {std::max(b.x, q[c].x), std::max(b.y, q[c].y), std::max(b.z, q[c].z)};
            }
            if (b.x < lo.x || a.x > hi.x || b.y < lo.y || a.y > hi.y || b.z < lo.z || a.z > hi.z) continue;
            const V3 e = q[1] - q[0], f = q[2] - q[0];
            const int n = std::max(1, (int)std::ceil(std::max({length(e), length(f), length(f - e)}) / .04f));
            for (int u = 0; u <= n; u++) for (int s = 0; u + s <= n; s++) {
                const V3 t = q[0] + e * (u / (float)n) + f * (s / (float)n);
                if (t.x > lo.x && t.x < hi.x && t.y > lo.y && t.y < hi.y && t.z > lo.z && t.z < hi.z) count[scene_->thingOf(i)]++;
            }
        }
    }
    std::vector<std::pair<int, int>> list;
    for (auto [t, n] : count) list.push_back({n, t});
    std::sort(list.rbegin(), list.rend());
    std::string s;
    for (size_t i = 0; i < list.size() && i < 4; i++) { auto &t = scene_->things()[list[i].second]; s += (i ? "；" : "") + name(t.name, t.lo, t.hi); }
    if (list.size() > 4) s += "；还有 " + std::to_string(list.size() - 4) + " 样";
    return s;
}

void Renderer::remember() {
    if (!before) before.reset(new Before{scene_->indices, scene_->instances, scene_->draws, scene_->verts.size(), scene_->origins.size(), scene_->textures.size(), scene_->materials.size()});
    stale = true;
}
std::string Renderer::undo() {
    if (!before) { std::printf("undo 没有要还原的\n"); return ""; }
    scene_->indices = before->indices;
    scene_->instances = before->instances;
    scene_->draws = before->draws;
    scene_->verts.resize(before->verts);
    scene_->origins.resize(before->origins);
    scene_->hidden.clear();
    scene_->changed();
    for (size_t i = before->textures; i < tex.size(); i++) { SDL_ReleaseGPUTexture(dev, tex[i].t); SDL_DestroySurface(scene_->textures[i].img); } // 放进来的模型的贴图
    tex.resize(before->textures);
    scene_->textures.resize(before->textures);
    scene_->materials.resize(before->materials);
    before.reset();
    stale = true;
    std::printf("undo 都还原了\n");
    return "";
}

// 没跟着动的东西：挨在一起的、挡路的框。范围太大（一口气改了到处都是的）就不说挨着谁了
static void tellLeft(const char *cmd, const Scene &s, const std::vector<Part> &was, V3 lo, V3 hi, const std::string &beside) {
    if (!beside.empty()) std::printf("%s   挨着、没动的：%s\n", cmd, beside.c_str());
    std::vector<const Rect *> walls;
    for (auto &r : s.solid) for (auto &p : was) if (r.x0 < p.hi.x && r.x1 > p.lo.x && r.z0 < p.hi.z && r.z1 > p.lo.z && p.hi.x - p.lo.x < 20 && p.hi.z - p.lo.z < 20) { walls.push_back(&r); break; }
    if (walls.empty()) return;
    std::printf("%s   走路还照原来的算，%d 个障碍没动：", cmd, (int)walls.size());
    for (size_t i = 0; i < walls.size() && i < 3; i++) std::printf("%sx %.2f 到 %.2f z %.2f 到 %.2f", i ? "；" : "", walls[i]->x0, walls[i]->x1, walls[i]->z0, walls[i]->z1);
    std::printf(walls.size() > 3 ? "…\n" : "\n");
}

// 选中的不止一样东西就说一声，免得以为只动了一样
std::string Renderer::kinds(const std::vector<int> &ids) const {
    std::set<int> all;
    for (int i : ids) all.insert(scene_->thingOf(i));
    return all.size() > 1 ? "（是 " + std::to_string(all.size()) + " 样东西）" : "";
}

std::string Renderer::hide(const Target &t) {
    int partly;
    std::string why;
    auto ids = scene_->choose(t, partly, why);
    if (!why.empty()) return why;
    V3 lo, hi;
    box(scene_->parts(), ids, lo, hi);
    const bool near_ = std::max(hi.x - lo.x, hi.z - lo.z) < 12;
    const std::string beside = near_ ? around(ids, lo + V3{0, .1f, 0}, hi) : "";
    remember();
    std::vector<Part> was;
    const std::string many = kinds(ids);
    int stay = 0;
    for (int i : ids) {
        const Part &p = scene_->parts()[i];
        Draw &d = scene_->draws[p.draw];
        const bool whole = p.from == d.firstIndex && p.to == d.firstIndex + d.indexCount;
        if (d.attach == DROPS) d.indexCount = 0; // 水珠每帧另摆，不看 instances
        else if (d.instanceCount == 1 && !d.firstInstance) std::fill(scene_->indices.begin() + p.from, scene_->indices.begin() + p.to, scene_->indices[p.from]);
        else if (whole) for (auto &row : scene_->instances[d.firstInstance + p.copy].row) for (float &k : row) k = 0;
        else { stay++; continue; }
        was.push_back(p);
        scene_->hidden[{p.draw, p.from, p.copy}] = {p.lo, p.hi};
    }
    scene_->changed();
    if (was.empty()) return "这些和别的连在一起，藏不了";
    std::printf("hide %s 藏掉 %d 件%s，x %.2f 到 %.2f，z %.2f 到 %.2f", t.word.c_str(), (int)was.size(), many.c_str(), tidy(lo.x), tidy(hi.x), tidy(lo.z), tidy(hi.z));
    if (partly) std::printf("；%d 件只有一部分在圈里，没动", partly);
    if (stay) std::printf("；%d 件藏不了", stay);
    std::printf("\n");
    tellLeft("hide", *scene_, was, lo, hi, beside);
    return "";
}

std::string Renderer::move(const Target &t, V3 by, float degrees) {
    int partly;
    std::string why;
    auto ids = scene_->choose(t, partly, why);
    if (!why.empty()) return why;
    int stay = 0;
    std::erase_if(ids, [&](int i) { auto &p = scene_->parts()[i]; auto &d = scene_->draws[p.draw]; bool no = d.attach != STATIC || ((d.instanceCount > 1 || d.firstInstance) && (p.from != d.firstIndex || p.to != d.firstIndex + d.indexCount)); stay += no; return no; });
    if (ids.empty()) return "这些会转、会动，挪不了";
    V3 lo, hi;
    box(scene_->parts(), ids, lo, hi);
    const std::string beside = std::max(hi.x - lo.x, hi.z - lo.z) < 12 ? around(ids, lo + V3{0, .1f, 0}, hi) : "";
    remember();
    const V3 mid{(lo.x + hi.x) / 2, 0, (lo.z + hi.z) / 2}, to = mid + by;
    const float C = std::cos(degrees * PI / 180), S = std::sin(degrees * PI / 180);
    const std::string many = kinds(ids);
    std::vector<Part> was;
    for (int i : ids) {
        const Part p = scene_->parts()[i];
        Draw &d = scene_->draws[p.draw];
        was.push_back(p);
        if (d.instanceCount == 1 && !d.firstInstance) { // 顶点抄一份再改，原来的不动，好还原
            std::map<Uint32, Uint32> moved;
            for (Uint32 k = p.from; k < p.to; k++) {
                auto [it, fresh] = moved.try_emplace(scene_->indices[k], (Uint32)scene_->verts.size() - d.vertexOffset);
                if (fresh) {
                    Vertex q = scene_->verts[d.vertexOffset + it->first];
                    const float x = q.pos[0] - mid.x, z = q.pos[2] - mid.z, a = q.nrm[0], b = q.nrm[2];
                    if (degrees) { q.pos[0] = to.x + C * x + S * z; q.pos[2] = to.z - S * x + C * z; q.nrm[0] = (Sint16)std::lround(std::clamp(C * a + S * b, -32767.f, 32767.f)); q.nrm[2] = (Sint16)std::lround(std::clamp(C * b - S * a, -32767.f, 32767.f)); }
                    else { q.pos[0] += by.x; q.pos[2] += by.z; }
                    q.pos[1] += by.y;
                    scene_->verts.push_back(q);
                }
                scene_->indices[k] = it->second;
            }
        } else {
            auto &m = scene_->instances[d.firstInstance + p.copy].row;
            if (degrees) {
                m[0][3] -= mid.x; m[2][3] -= mid.z;
                for (int k = 0; k < 4; k++) { const float a = m[0][k], b = m[2][k]; m[0][k] = C * a + S * b; m[2][k] = C * b - S * a; }
                m[0][3] += mid.x; m[2][3] += mid.z;
            }
            m[0][3] += by.x; m[1][3] += by.y; m[2][3] += by.z;
        }
    }
    scene_->changed();
    // 按新位置放大外面的球，免得走到画面边上就不画了
    V3 nlo, nhi;
    box(scene_->parts(), ids, nlo, nhi);
    for (int i : ids) {
        auto &p = scene_->parts()[i];
        Draw &d = scene_->draws[p.draw];
        const V3 c = d.center, f{std::max(std::fabs(p.lo.x - c.x), std::fabs(p.hi.x - c.x)), std::max(std::fabs(p.lo.y - c.y), std::fabs(p.hi.y - c.y)), std::max(std::fabs(p.lo.z - c.z), std::fabs(p.hi.z - c.z))};
        d.radius = std::max(d.radius, length(f));
    }
    std::printf("move %s 挪了 %d 件%s，现在在 x %.2f 到 %.2f，y %.2f 到 %.2f，z %.2f 到 %.2f", t.word.c_str(), (int)ids.size(), many.c_str(), tidy(nlo.x), tidy(nhi.x), tidy(nlo.y), tidy(nhi.y), tidy(nlo.z), tidy(nhi.z));
    if (partly) std::printf("；%d 件只有一部分在圈里，没动", partly);
    if (stay) std::printf("；%d 件会转、会动的没动", stay);
    std::printf("\n");
    tellLeft("move", *scene_, was, lo, hi, beside);
    return "";
}

std::string Renderer::place(const std::string &path, float x, float z, float tall, float degrees) {
    Model m;
    std::string why = loadModel(path, m);
    const V3 size = m.hi - m.lo;
    const float wide = std::max(size.x, size.z), k = tall / size.y;
    if (why.empty() && !(size.y > wide * 1e-4f)) why = "模型是平的，没有高度，缩放不了：" + path;
    char say[120];
    if (why.empty() && std::max(tall, wide * k) > 500) { std::snprintf(say, sizeof say, "缩放到 %g 米高，会有 %.0f 米宽，太大了", tall, wide * k); why = say; }
    if (!why.empty()) { for (auto &i : m.images) SDL_DestroySurface(i.img); return why; }
    remember();
    // 转好、缩放好，底面正中放在 x z，踩在地上
    const float C = std::cos(degrees * PI / 180) * k, S = std::sin(degrees * PI / 180) * k;
    V3 floor_{x, 0, z}, lo{1e9f, 1e9f, 1e9f}, hi = lo * -1;
    scene_->hit({x, 1.5f, z}, {0, -1, 0}, 1e9f, floor_); // 从一米半往下找，免得落在屋顶上；下面什么都没有就算 0
    for (auto &v : m.verts) {
        const float a = v.pos[0], b = v.pos[2], p = v.nrm[0], q = v.nrm[2];
        v.pos[0] = C * a + S * b; v.pos[1] = (v.pos[1] - m.lo.y) * k + floor_.y; v.pos[2] = C * b - S * a;
        v.nrm[0] = (Sint16)std::lround(std::clamp((C * p + S * q) / k, -32767.f, 32767.f)); v.nrm[2] = (Sint16)std::lround(std::clamp((C * q - S * p) / k, -32767.f, 32767.f));
    }
    for (Uint32 i : m.indices) { const float *p = m.verts[i].pos; lo = {std::min(lo.x, p[0]), std::min(lo.y, p[1]), std::min(lo.z, p[2])}; hi = {std::max(hi.x, p[0]), std::max(hi.y, p[1]), std::max(hi.z, p[2])}; }
    const V3 go{x - (lo.x + hi.x) / 2, 0, z - (lo.z + hi.z) / 2};
    for (auto &v : m.verts) { v.pos[0] += go.x; v.pos[2] += go.z; }
    lo = lo + go; hi = hi + go;

    const int firstTex = (int)tex.size(), firstMat = (int)scene_->materials.size(), base = (int)scene_->verts.size();
    if (!m.images.empty()) {
        auto *cmd = SDL_AcquireGPUCommandBuffer(dev);
        for (auto &i : m.images) { tex.emplace_back(); upload(cmd, i.img, false, i.repeat, tex.back()); scene_->textures.push_back(i); }
        SDL_SubmitGPUCommandBuffer(cmd);
    }
    for (auto q : m.materials) { if (q.tex >= 0) q.tex += firstTex; scene_->materials.push_back(q); }
    const std::string who = "place " + path.substr(path.find_last_of("/\\") + 1);
    std::vector<int> mine;
    for (auto &p : m.pieces) {
        scene_->origins.push_back({(int)scene_->draws.size(), 0, who, ""});
        scene_->draws.push_back({firstMat + p.mat, STATIC, CAST | RECEIVE, (Uint32)scene_->indices.size(), p.count, 0, 1, base, (lo + hi) * .5f, length(hi - lo) / 2});
        scene_->indices.insert(scene_->indices.end(), m.indices.begin() + p.first, m.indices.begin() + p.first + p.count);
    }
    scene_->verts.insert(scene_->verts.end(), m.verts.begin(), m.verts.end());
    scene_->changed();
    for (int i = 0; i < (int)scene_->parts().size(); i++) if (scene_->parts()[i].draw >= int(scene_->draws.size() - m.pieces.size())) mine.push_back(i);
    std::printf("%s 长宽高 %.2f x %.2f x %.2f 米，底在 y %.2f，%d 个三角形", who.c_str(), hi.x - lo.x, hi.z - lo.z, hi.y - lo.y, tidy(lo.y), int(m.indices.size() / 3));
    for (size_t i = 0; i < m.images.size(); i++) std::printf("，贴图 %d（%dx%d）", firstTex + (int)i, m.images[i].w, m.images[i].h);
    std::printf("%s；角色走得过去，不算障碍\n", m.note.c_str());
    if (auto hits = around(mine, lo + V3{.02f, .1f, .02f}, hi - V3{.02f, 0, .02f}); !hits.empty()) std::printf("place   碰到了：%s\n", hits.c_str());
    return "";
}