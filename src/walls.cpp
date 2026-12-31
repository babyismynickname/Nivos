// 障碍跟着东西变。场景包里的障碍只是一个个框，没写是谁的，就看原来的框里装着什么。
// 每改一次都从原来的框重新算，不在改过的上面再改：来回挪、转多少次都不会越积越多
#include "scene.h"

constexpr float CELL = .1f;        // 一格多大，米
constexpr float LOW = .1f, HIGH = 2; // 离地这么高的东西才挡路

namespace {
struct Grid { // 从 (x, z) 起的一片格子
    float x, z;
    int w, h;
    std::vector<char> on;
    Grid(Rect r, float more) : x(r.x0 - more), z(r.z0 - more), w(std::max(1, (int)std::ceil((r.x1 - r.x0 + more * 2) / CELL))), h(std::max(1, (int)std::ceil((r.z1 - r.z0 + more * 2) / CELL))), on(size_t(w) * h) {}
    char &at(float px, float pz) { return on[size_t(std::clamp(int((pz - z) / CELL), 0, h - 1)) * w + std::clamp(int((px - x) / CELL), 0, w - 1)]; }
    // 围在里面的也填上：从外面淹进来，淹不到的就是。围起来的地方太大（院子）就不填
    Grid filled() const {
        Grid g = *this;
        const int W = w + 2, H = h + 2; // 外面加一圈空的
        std::vector<char> wet(size_t(W) * H);
        std::vector<int> todo{0};
        wet[0] = 1;
        while (!todo.empty()) {
            const int c = todo.back(), i = c % W, j = c / W;
            todo.pop_back();
            auto go = [&](int i, int j) {
                if (i < 0 || j < 0 || i >= W || j >= H || wet[size_t(j) * W + i]) return;
                if (i > 0 && j > 0 && i <= w && j <= h && on[size_t(j - 1) * w + i - 1]) return;
                wet[size_t(j) * W + i] = 1;
                todo.push_back(j * W + i);
            };
            go(i - 1, j); go(i + 1, j); go(i, j - 1); go(i, j + 1);
        }
        for (int k = 0; k < W * H; k++) {
            if (wet[k]) continue;
            // 一片淹不到的：把里面空的格子数一数
            std::vector<int> all{k};
            wet[k] = 1;
            size_t empty = 0;
            for (size_t n = 0; n < all.size(); n++) {
                const int c = all[n], i = c % W, j = c / W;
                empty += !on[size_t(j - 1) * w + i - 1];
                for (int q : {c - 1, c + 1, c - W, c + W}) if (!wet[q]) { wet[q] = 1; all.push_back(q); }
            }
            if (empty * CELL * CELL <= 40) for (int c : all) g.on[size_t(c / W - 1) * w + c % W - 1] = 1;
        }
        return g;
    }
    // 一行里连着的并成一块，上下一样宽的再并
    std::vector<Rect> rects() const {
        std::vector<Rect> out;
        for (int j = 0; j < h; j++) for (int i = 0; i < w;) {
            if (!on[size_t(j) * w + i]) { i++; continue; }
            int k = i;
            while (k < w && on[size_t(j) * w + k]) k++;
            const Rect r{x + i * CELL, x + k * CELL, z + j * CELL, z + (j + 1) * CELL};
            auto up = std::find_if(out.begin(), out.end(), [&](const Rect &q) { return std::fabs(q.x0 - r.x0) + std::fabs(q.x1 - r.x1) + std::fabs(q.z1 - r.z0) < .01f; });
            if (up == out.end()) out.push_back(r);
            else up->z1 = r.z1;
            i = k;
        }
        return out;
    }
};
}

static bool blocks(const Draw &d, const Part &p) { return d.attach == STATIC && !(d.flags & CARDS) && p.hi.y > LOW && p.lo.y < HIGH; }

// 第一次改之前记下每个框里原来装着谁、各占哪些格子
void Scene::keepWalls() {
    if (kept_) return;
    kept_ = true;
    std::vector<int> solids;
    for (int i = 0; i < (int)parts().size(); i++) if (blocks(draws[parts_[i].draw], parts_[i])) solids.push_back(i);
    for (auto &r : solid) {
        Wall one{r, {}};
        const V3 lo{r.x0 - CELL, LOW, r.z0 - CELL}, hi{r.x1 + CELL, HIGH, r.z1 + CELL};
        for (int i : solids) {
            const Part &p = parts_[i];
            if (p.hi.x < lo.x || p.lo.x > hi.x || p.hi.z < lo.z || p.lo.z > hi.z) continue;
            Grid g(r, CELL);
            touch(p, lo, hi, CELL / 2, [&](V3 q) { g.at(q.x, q.z) = 1; });
            std::vector<int> cells;
            for (int k = 0; k < (int)g.on.size(); k++) if (g.on[k]) cells.push_back(k);
            if (!cells.empty()) one.in.push_back({i, std::move(cells)});
        }
        walls_.push_back(std::move(one));
    }
    known_ = (int)parts_.size();
}

void Scene::pose(int part, V3 mid, V3 by, float degrees) {
    Pose &p = poses_[part];
    const float C = std::cos(degrees * PI / 180), S = std::sin(degrees * PI / 180), x = p.to.x - mid.x, z = p.to.z - mid.z;
    p.to = {C * x + S * z + mid.x + by.x, p.to.y + by.y, C * z - S * x + mid.z + by.z};
    p.degrees = std::remainder(p.degrees + degrees, 360.f);
}

std::vector<Rect> Scene::footprint(const std::vector<int> &ids, float low, float high, const Rect *in) const {
    Rect r{1e9f, -1e9f, 1e9f, -1e9f};
    for (int i : ids) { const Part &p = parts()[i]; if (p.lo.y < high && p.hi.y > low) r = {std::min(r.x0, p.lo.x), std::max(r.x1, p.hi.x), std::min(r.z0, p.lo.z), std::max(r.z1, p.hi.z)}; }
    if (in) r = {std::max(r.x0, in->x0), std::min(r.x1, in->x1), std::max(r.z0, in->z0), std::min(r.z1, in->z1)};
    if (r.x0 > r.x1 || r.z0 > r.z1) return {};
    Grid g(r, 0);
    for (int i : ids) touch(parts_[i], {r.x0 - .001f, low, r.z0 - .001f}, {r.x1 + .001f, high, r.z1 + .001f}, CELL / 2, [&](V3 p) { g.at(p.x, p.z) = 1; });
    return g.filled().rects();
}

Scene::Rewall Scene::rewall(const std::vector<int> &now, float low, float high) {
    std::vector<char> asked(parts().size()), done(parts_.size()); // done：障碍已经由原来的框代表了
    for (int i : now) asked[i] = 1;
    // 每件现在是什么样：0 没动过，1 藏了，2 起是一起挪的同一批
    std::map<std::tuple<float, float, float, float>, int> kinds;
    std::vector<int> kind(parts_.size());
    std::vector<Pose> moves(2);
    for (auto &[i, p] : poses_) {
        auto [it, fresh] = kinds.try_emplace({std::round(p.to.x * 1e3f), std::round(p.to.y * 1e3f), std::round(p.to.z * 1e3f), std::round(p.degrees * 1e2f)}, (int)moves.size());
        if (fresh) moves.push_back(p);
        if (i < (int)kind.size() && (p.to.x || p.to.y || p.to.z || p.degrees)) kind[i] = it->second;
    }
    for (int i = 0; i < (int)parts_.size(); i++) if (parts_[i].gone) kind[i] = 1;

    Rewall told;
    solid.clear();
    for (auto &w : walls_) {
        std::map<int, int> count; // 现在是哪一种 → 占几格
        bool mine = false;
        for (auto &[i, cells] : w.in) { count[kind[i]] += (int)cells.size(); mine |= asked[i]; }
        const int still = count[0];
        count.erase(0);
        if (count.empty()) { solid.push_back(w.r); told.blocks |= mine; continue; } // 没动过，或者又挪回原处了
        const int most = std::max_element(count.begin(), count.end(), [](auto &a, auto &b) { return a.second < b.second; })->first;
        // 动了的占一半以上、而且框没比它们大出多少，框才跟着走。几件叠在同一格只算一格
        std::vector<char> theirs, any;
        Rect box{1e9f, -1e9f, 1e9f, -1e9f};
        const Grid size(w.r, CELL);
        theirs.resize(size.on.size()); any.resize(size.on.size());
        for (auto &[i, cells] : w.in) for (int c : cells) {
            any[c] = 1;
            if (kind[i] != most) continue;
            theirs[c] = 1;
            const float x = size.x + (c % size.w + .5f) * CELL, z = size.z + (c / size.w + .5f) * CELL;
            box = {std::min(box.x0, x - .4f), std::max(box.x1, x + .4f), std::min(box.z0, z - .4f), std::max(box.z1, z + .4f)};
        }
        const float over = std::max(0.f, std::min(box.x1, w.r.x1) - std::max(box.x0, w.r.x0)) * std::max(0.f, std::min(box.z1, w.r.z1) - std::max(box.z0, w.r.z0)), whole = (w.r.x1 - w.r.x0) * (w.r.z1 - w.r.z0);
        // 没动的东西还占着哪里：花草也算，免得把一整块菜地当成没东西的
        Rect rest{1e9f, -1e9f, 1e9f, -1e9f};
        std::vector<int> stay;
        for (int i = 0; i < std::min(known_, (int)parts_.size()); i++) {
            const Part &p = parts_[i];
            if (kind[i] || draws[p.draw].attach != STATIC || p.hi.x < w.r.x0 || p.lo.x > w.r.x1 || p.hi.z < w.r.z0 || p.lo.z > w.r.z1) continue;
            touch(p, {w.r.x0, LOW, w.r.z0}, {w.r.x1, HIGH, w.r.z1}, CELL / 2, [&](V3 q) { rest = {std::min(rest.x0, q.x), std::max(rest.x1, q.x), std::min(rest.z0, q.z), std::max(rest.z1, q.z)}; });
            if (blocks(draws[p.draw], p)) stay.push_back(i);
        }
        const bool empty = rest.x0 > rest.x1;
        if (empty || (std::count(theirs.begin(), theirs.end(), 1) * 2 >= std::count(any.begin(), any.end(), 1) && over >= whole * .7f)) {
            told.took += mine;
            const Pose &p = moves[most];
            if (most > 1 && std::fabs(p.to.y) < .05f) { // 没抬没埋的，框整个挪过去；上下动过的照现在的样子另算
                for (Rect q : turnRect(w.r, {}, p.to, p.degrees)) solid.push_back(q);
                for (auto &[i, cells] : w.in) if (kind[i] == most) done[i] = 1;
            }
            if (still) for (Rect q : footprint(stay, low, high, &w.r)) solid.push_back(q); // 框里没动的东西照自己的样子接着挡
        } else {
            // 主要是别的东西，框留着。动了的原来站在别人外面的话，那一边收到别人的边上
            told.left += mine;
            Rect r = w.r, m{1e9f, -1e9f, 1e9f, -1e9f};
            for (auto &[i, cells] : w.in) if (kind[i]) for (int c : cells) { const float x = size.x + (c % size.w + .5f) * CELL, z = size.z + (c / size.w + .5f) * CELL; m = {std::min(m.x0, x), std::max(m.x1, x), std::min(m.z0, z), std::max(m.z1, z)}; }
            if (m.x0 < rest.x0 - CELL * 2) r.x0 = std::max(r.x0, rest.x0);
            if (m.x1 > rest.x1 + CELL * 2) r.x1 = std::min(r.x1, rest.x1);
            if (m.z0 < rest.z0 - CELL * 2) r.z0 = std::max(r.z0, rest.z0);
            if (m.z1 > rest.z1 + CELL * 2) r.z1 = std::min(r.z1, rest.z1);
            solid.push_back(r);
        }
    }
    // 挪过的、放进来的，没有框代表的，照现在的样子算
    std::map<int, std::vector<int>> loose;
    for (int i = 0; i < (int)parts_.size(); i++) if (!done[i] && kind[i] != 1 && (kind[i] || i >= known_) && blocks(draws[parts_[i].draw], parts_[i])) loose[i >= known_ && !kind[i] ? -thingOf(i) - 1 : kind[i]].push_back(i);
    for (auto &[k, ids] : loose) {
        const auto more = footprint(ids, low, high, nullptr);
        solid.insert(solid.end(), more.begin(), more.end());
    }
    for (int i : now) if (!done[i] && kind[i] > 1 && blocks(draws[parts_[i].draw], parts_[i]) && !footprint({i}, low, high, nullptr).empty()) { told.blocks = true; break; }
    for (int i : now) told.blocks |= done[i];
    walls++;
    return told;
}

void Scene::forgetPoses() { poses_.clear(); walls++; } // 原来的框没变，记下的还能用

std::vector<Rect> turnRect(Rect r, V3 mid, V3 to, float degrees) {
    const float C = std::cos(degrees * PI / 180), S = std::sin(degrees * PI / 180);
    Rect out{1e9f, -1e9f, 1e9f, -1e9f};
    for (int k = 0; k < 4; k++) {
        const float x = (k & 1 ? r.x1 : r.x0) - mid.x, z = (k & 2 ? r.z1 : r.z0) - mid.z, px = to.x + C * x + S * z, pz = to.z - S * x + C * z;
        out = {std::min(out.x0, px), std::max(out.x1, px), std::min(out.z0, pz), std::max(out.z1, pz)};
    }
    if (std::min(std::fabs(C), std::fabs(S)) < 1e-3f) return {out}; // 正着转，还是一个方块
    Grid g(out, 0);
    for (int j = 0; j < g.h; j++) for (int i = 0; i < g.w; i++) {
        const float px = g.x + (i + .5f) * CELL - to.x, pz = g.z + (j + .5f) * CELL - to.z, x = mid.x + C * px - S * pz, z = mid.z + S * px + C * pz; // 转回去看在不在原来的框里
        g.on[size_t(j) * g.w + i] = x > r.x0 - .03f && x < r.x1 + .03f && z > r.z0 - .03f && z < r.z1 + .03f;
    }
    return g.rects();
}
