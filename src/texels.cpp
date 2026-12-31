// 重画贴图之前查的：哪些贴图拉长了、太糊、太细，一张贴图用在哪
#include "render.h"
#include <cstdio>
#include <map>
#include <set>

template <class F> void Renderer::texels(const Part &p, F each) const {
    const Draw &d = scene_->draws[p.draw];
    const Material &m = scene_->materials[d.mat];
    const Tex &x = tex[m.tex];
    const float ku = m.uv.x * x.kx * x.w, kv = m.uv.y * x.ky * x.h; // 换过的图按换上去的算
    for (Uint32 k = p.from; k < p.to; k += 3) {
        const V3 o = scene_->corner(p, k), e = scene_->corner(p, k + 1) - o, f = scene_->corner(p, k + 2) - o;
        const float area = length(cross(e, f)) / 2;
        if (area < 1e-8f) continue;
        const float *a = scene_->verts[d.vertexOffset + scene_->indices[k]].uv, *b = scene_->verts[d.vertexOffset + scene_->indices[k + 1]].uv, *c = scene_->verts[d.vertexOffset + scene_->indices[k + 2]].uv;
        const float u1 = (b[0] - a[0]) * ku, v1 = (b[1] - a[1]) * kv, u2 = (c[0] - a[0]) * ku, v2 = (c[1] - a[1]) * kv, det = std::fabs(u1 * v2 - u2 * v1);
        const float mu = length(e * v2 - f * v1), mv = length(f * u1 - e * u2);
        const bool flat = !(det > 1e-4f && mu > 0 && mv > 0); // 整片只用了图上一个点、一条线
        each(area, flat ? 0 : det / mu, flat ? 0 : det / mv);
    }
}

static std::string inner(const std::string &who) { return who.substr(0, who.find(" ← ")); } // 最里面那一层：真正画它的那一行

namespace {
struct Row { // 同一张贴图、同一行画的。点很多，用双精度加
    int parts = 0;
    double area = 0, sized = 0, across = 0, down = 0, low = 1e9, high = 0; // sized：量得出每米几个点的有多少平方米
    std::map<int, double> things;                 // 哪样东西占了多少
    std::map<std::pair<int, int>, double> stands; // 哪样东西、在第几处看见的多少
    void add(double a, double x, double y) { area += a; if (x > 0) { sized += a; across += std::log(x) * a; down += std::log(y) * a; } }
    void take(const Row &p, int thing) { // 加上一件
        parts++; area += p.area; sized += p.sized; across += p.across; down += p.down; things[thing] += p.area;
        if (p.sized > 0) { const double each = std::exp((p.across + p.down) / 2 / p.sized); low = std::min(low, each); high = std::max(high, each); }
    }
    std::string dense() const {
        char s[80];
        if (!sized) return area > 0 ? "，整片只用了图上一个点或一条线" : "";
        if (high - low < 1) std::snprintf(s, sizeof s, "，每米 %.0f 点", low); else std::snprintf(s, sizeof s, "，每米 %.0f 到 %.0f 点", low, high);
        return s;
    }
    int top() const { return std::max_element(things.begin(), things.end(), [](auto &a, auto &b) { return a.second < b.second; })->first; }
    std::string where(const Scene &s) const { const auto &t = s.things()[top()]; return name(t.name, t.lo, t.hi); } // 占得最多的那一样
};
}

std::string Renderer::sharp(const std::vector<View> &views, size_t most) {
    if (!scene_->originsWhy.empty()) return scene_->originsWhy;
    // 只算画面上看得见的点：藏在屋顶底下、背面的贴图再糊也不要紧
    struct Spot { int tex, part, view; float across, down; };
    std::vector<Spot> spots;
    const int W = w, H = h;
    resize(std::max(16, 180 * W / H), 180);
    std::vector<float> near_; // 每处的画面上，角色那里一米占几个点
    for (int i = 0; i < (int)views.size(); i++) {
        const View &v = views[i];
        near_.push_back(1080 / (2 * std::tan(FOV / 2) * std::max(.1f, dot(v.petPos - v.eye, normalize(v.target - v.eye)))));
        for (auto &d : ask(v)) {
            if (d.draw < 0 || d.mx <= 0 || d.my <= 0) continue;
            const Draw &draw = scene_->draws[(int)d.draw];
            const int t = scene_->materials[draw.mat].tex;
            if (t >= 0 && !(draw.flags & CARDS)) spots.push_back({t, scene_->partAt((int)d.draw, (int)d.tri, (int)d.copy), i, tex[t].w / d.mx, tex[t].h / d.my});
        }
    }
    resize(W, H);
    if (spots.empty()) return "画面上没有铺了贴图的东西";
    std::vector<float> dense;
    for (auto &s : spots) dense.push_back(std::sqrt(s.across * s.down));
    std::sort(dense.begin(), dense.end());
    std::sort(near_.begin(), near_.end());
    auto at = [&](double share) { return dense[size_t(share * (dense.size() - 1))]; };
    const float mid = at(.5);
    std::printf("sharp 看了 %d 处的画面：贴图每米 %.0f 点（中间值），九成在 %.0f 到 %.0f 之间；1080 高的画面上，角色那里一米占 %.0f 点\n", (int)views.size(), mid, at(.05), at(.95), near_[near_.size() / 2]);

    static const char *what[] = {"拉长了", "太糊", "太细"};
    std::map<std::pair<int, std::string>, Row> rows[3];
    size_t sum[3] = {};
    for (auto &s : spots) {
        const float least = std::min(s.across, s.down), other = std::max(s.across, s.down);
        // 拉长：一个方向不到中间的一半，另一个方向是它的 3 倍以上。糊：两个方向平均不到一半。细：两个方向都超过两倍。只有一个方向太密的是薄薄的侧边，看不出来，不算
        const int k = least < mid / 2 && other > 3 * least ? 0 : std::sqrt(least * other) < mid / 2 ? 1 : least > mid * 2 ? 2 : -1;
        if (k < 0 || s.part < 0) continue;
        sum[k]++;
        Row &row = rows[k][{s.tex, inner(scene_->parts()[s.part].by->who)}];
        const int thing = scene_->thingOf(s.part);
        row.add(1, least, other);
        row.things[thing]++;
        row.stands[{thing, s.view}]++;
    }
    for (int k = 0; k < 3; k++) {
        std::vector<std::pair<std::pair<int, std::string>, Row>> list(rows[k].begin(), rows[k].end());
        std::stable_sort(list.begin(), list.end(), [](auto &a, auto &b) { return a.second.area > b.second.area; });
        std::printf("sharp %s：占看得见的 %.1f%%\n", what[k], sum[k] * 100. / spots.size());
        size_t i = 0;
        for (; i < list.size() && i < most && list[i].second.area > spots.size() * 5e-4; i++) { // 不到万分之五的看不出来
            auto &[key, r] = list[i];
            const int thing = r.top();
            int stand = 0; // 站在哪里看得见最多
            double seen_ = 0;
            for (auto it = r.stands.lower_bound({thing, 0}); it != r.stands.end() && it->first.first == thing; ++it) if (it->second > seen_) { seen_ = it->second; stand = it->first.second; }
            std::printf("sharp   占 %.2f%%，稀的方向每米 %.0f 点，密的 %.0f 点：贴图 %d（%dx%d），%s，最多的一处 %s，站在 %.1f %.1f 看得见\n", r.area * 100. / spots.size(), std::exp(r.across / r.sized), std::exp(r.down / r.sized), key.first, tex[key.first].w, tex[key.first].h, key.second.c_str(), r.where(*scene_).c_str(), views[stand].petPos.x, views[stand].petPos.z);
        }
        if (i < list.size()) std::printf("sharp   还有 %d 种更少的没列\n", int(list.size() - i));
    }
    return "";
}

std::string Renderer::uses(int i) const {
    if (i < 0 || i >= (int)tex.size()) return "没有这张贴图，编号是 0 到 " + std::to_string((int)tex.size() - 1);
    if (!scene_->originsWhy.empty()) return scene_->originsWhy;
    std::map<std::string, Row> rows;
    std::map<std::string, std::set<int>> also; // 同一行还画了哪些贴图
    auto &all = scene_->parts();
    int parts = 0;
    double area = 0;
    for (int k = 0; k < (int)all.size(); k++) {
        const Part &p = all[k];
        const int t = scene_->materials[scene_->draws[p.draw].mat].tex;
        if (p.gone || t < 0 || p.from >= p.to) continue;
        const std::string who = inner(p.by->who);
        also[who].insert(t);
        if (t != i) continue;
        Row one;
        texels(p, [&](float s, float across, float down) { one.add(s, across, down); });
        parts++; area += one.area;
        rows[who].take(one, scene_->thingOf(k));
    }
    std::printf("uses %d（%dx%d）%d 件在用，一共 %.1f 平方米，是 %d 行画的\n", i, tex[i].w, tex[i].h, parts, area, (int)rows.size());
    std::vector<std::pair<std::string, Row>> list(rows.begin(), rows.end());
    std::stable_sort(list.begin(), list.end(), [](auto &a, auto &b) { return a.second.area > b.second.area; });
    const size_t most = 10;
    for (size_t k = 0; k < list.size() && k < most; k++) {
        auto &[who, r] = list[k];
        std::printf("uses   %s：%d 件，%.1f 平方米", who.c_str(), r.parts, r.area);
        std::printf("%s，最大一处 %s", r.dense().c_str(), r.where(*scene_).c_str());
        auto &others = also[who];
        if (others.size() > 1) {
            std::printf("；这一行还画了另外 %d 张：", (int)others.size() - 1);
            int n = 0;
            for (int t : others) if (t != i && n++ < 6) std::printf("%s%d", n > 1 ? "、" : "", t);
            std::printf(others.size() > 7 ? "…" : "");
        }
        std::printf("\n");
    }
    if (list.size() > most) std::printf("uses   还有 %d 行更小的没列\n", int(list.size() - most));
    return "";
}

std::string Renderer::uses(const Target &t) const {
    int partly;
    std::string why;
    auto ids = scene_->choose(t, partly, why);
    if (!why.empty()) return why;
    std::map<int, int> total; // 全场景有几件在用
    for (auto &p : scene_->parts()) if (!p.gone && p.from < p.to) total[scene_->materials[scene_->draws[p.draw].mat].tex]++;
    std::map<int, Row> rows;
    int bare = 0;
    for (int i : ids) {
        const Part &p = scene_->parts()[i];
        const int k = scene_->materials[scene_->draws[p.draw].mat].tex;
        if (k < 0) { bare++; continue; }
        Row one;
        texels(p, [&](float s, float across, float down) { one.add(s, across, down); });
        rows[k].take(one, scene_->thingOf(i));
    }
    std::printf("uses %s %d 件，用了 %d 张贴图", t.word.c_str(), (int)ids.size(), (int)rows.size());
    if (bare) std::printf("；其中 %d 件没有贴图，只有颜色", bare);
    if (partly) std::printf("；还有 %d 件只有一部分在圈里，没算", partly);
    std::printf("\n");
    std::vector<std::pair<int, Row>> list(rows.begin(), rows.end());
    std::stable_sort(list.begin(), list.end(), [](auto &a, auto &b) { return a.second.area > b.second.area; });
    const size_t most = 12;
    for (size_t k = 0; k < list.size() && k < most; k++) {
        auto &[i, r] = list[k];
        std::printf("uses   贴图 %d（%dx%d）%d 件，%.1f 平方米", i, tex[i].w, tex[i].h, r.parts, r.area);
        std::printf("%s", r.dense().c_str());
        if (total[i] > r.parts) std::printf("；别处还有 %d 件在用", total[i] - r.parts);
        std::printf("\n");
    }
    if (list.size() > most) std::printf("uses   还有 %d 张更小的没列\n", int(list.size() - most));
    return "";
}
