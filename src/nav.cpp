#include "nav.h"
#include <functional>
#include <queue>

constexpr float CELL = .2f; // 格子的边长，米
constexpr float BODY = .22f; // 离障碍至少这么远才能走，米

bool Nav::inSolid(float x, float z, float m) const {
    for (auto &c : circles) if (std::hypot(x - c.x, z - c.z) < c.r + m) return true;
    for (auto &r : scene->solid) if (x > r.x0 - m && x < r.x1 + m && z > r.z0 - m && z < r.z1 + m) return true;
    return false;
}
bool Nav::canWalk(float x, float z) const {
    if (inSolid(x, z, BODY)) return false;
    for (auto &r : scene->walk) if (x > r.x0 && x < r.x1 && z > r.z0 && z < r.z1) return true;
    return false;
}

void Nav::build(const Scene &s, std::vector<Circle> more) {
    scene = &s;
    circles = std::move(more);
    float x1 = -1e9f, z1 = -1e9f;
    gx = gz = 1e9f;
    for (auto &r : s.walk) { gx = std::min(gx, r.x0); gz = std::min(gz, r.z0); x1 = std::max(x1, r.x1); z1 = std::max(z1, r.z1); }
    gw = (int)std::ceil((x1 - gx) / CELL);
    gh = (int)std::ceil((z1 - gz) / CELL);
    area.assign(gw * gh, 0);
    for (int i = 0; i < gw * gh; i++) { V3 m = middle(i); area[i] = canWalk(m.x, m.z) ? -1 : 0; }
    int n = 0;
    std::vector<int> todo;
    for (int i = 0; i < gw * gh; i++) {
        if (area[i] != -1) continue;
        area[i] = ++n;
        todo.assign(1, i);
        while (!todo.empty()) {
            int c = todo.back(), cx = c % gw, cz = c / gw;
            todo.pop_back();
            auto go = [&](bool ok, int k) { if (ok && area[k] == -1) { area[k] = n; todo.push_back(k); } };
            go(cx > 0, c - 1); go(cx < gw - 1, c + 1); go(cz > 0, c - gw); go(cz < gh - 1, c + gw);
        }
    }
}
V3 Nav::middle(int c) const { return {gx + (c % gw + .5f) * CELL, 0, gz + (c / gw + .5f) * CELL}; }
int Nav::cell(float px, float pz) const {
    int cx = (int)std::floor((px - gx) / CELL), cz = (int)std::floor((pz - gz) / CELL);
    return cx < 0 || cz < 0 || cx >= gw || cz >= gh ? -1 : cz * gw + cx;
}
int Nav::nearest(float px, float pz, int in) const {
    int best = -1;
    float d = 1e18f;
    for (int i = 0; i < gw * gh; i++) {
        if (!area[i] || (in && area[i] != in)) continue;
        V3 m = middle(i);
        float q = (m.x - px) * (m.x - px) + (m.z - pz) * (m.z - pz);
        if (q < d) { d = q; best = i; }
    }
    return best;
}
int Nav::stand(float px, float pz) const {
    int c = cell(px, pz);
    return c < 0 || !area[c] ? nearest(px, pz, 0) : c;
}
Near Nav::look(float x, float z, float reach, V3 from) const {
    Near n{};
    int c = cell(x, z), me = stand(from.x, from.z);
    n.any = me >= 0;
    n.spot = {x, 0, z};
    if (c >= 0 && area[c]) n.why = area[c] == area[me] ? Near::OPEN : Near::CUT_OFF;
    else if (inSolid(x, z)) n.why = Near::INSIDE;
    else if (c >= 0 && inSolid(middle(c).x, middle(c).z, BODY)) n.why = Near::TOO_CLOSE;
    else n.why = Near::OUTSIDE;
    if (n.any && n.why != Near::OPEN) n.spot = middle(nearest(x, z, area[me]));

    auto add = [&](bool round, Rect r, V3 to, float dist) { if (dist <= reach) n.blocks.push_back({round, r, dist, to}); };
    for (auto &r : scene->solid) { V3 to{std::clamp(x, r.x0, r.x1) - x, 0, std::clamp(z, r.z0, r.z1) - z}; add(false, r, to, length(to)); }
    for (auto &o : circles) { V3 to{o.x - x, 0, o.z - z}; add(true, {o.x - o.r, o.x + o.r, o.z - o.r, o.z + o.r}, to, std::max(0.f, length(to) - o.r)); }
    std::stable_sort(n.blocks.begin(), n.blocks.end(), [](auto &a, auto &b) { return a.dist < b.dist; });
    return n;
}
bool Nav::clear(V3 a, V3 b) const {
    int n = (int)std::ceil(length(b - a) / .05f);
    for (int i = 0; i <= n; i++) { V3 p = a + (b - a) * (n ? i / (float)n : 0); int c = cell(p.x, p.z); if (c < 0 || !area[c]) return false; }
    return true;
}

std::vector<V3> Nav::route(float x, float z, float tx, float tz) const {
    int from = stand(x, z), to = cell(tx, tz);
    if (from < 0) return {};
    V3 end{tx, 0, tz};
    if (to < 0 || area[to] != area[from]) { to = nearest(tx, tz, area[from]); end = middle(to); }
    if (std::hypot(end.x - x, end.z - z) < .15f) return {}; // 就在脚下

    // A*：八个方向，斜着走时两边都要空，免得蹭墙角
    static const int DX[8] = {1, -1, 0, 0, 1, 1, -1, -1}, DZ[8] = {0, 0, 1, -1, 1, -1, 1, -1};
    std::vector<float> cost(gw * gh, 1e9f);
    std::vector<int> prev(gw * gh, -1);
    using Node = std::pair<float, int>;
    std::priority_queue<Node, std::vector<Node>, std::greater<Node>> open;
    auto left = [&](int c) { float a = (float)std::abs(c % gw - to % gw), b = (float)std::abs(c / gw - to / gw); return std::max(a, b) + .4142f * std::min(a, b); };
    cost[from] = 0;
    open.push({left(from), from});
    while (!open.empty()) {
        auto [f, c] = open.top();
        open.pop();
        if (c == to) break;
        if (f > cost[c] + left(c) + 1e-3f) continue; // 已经有更近的走法
        int cx = c % gw, cz = c / gw;
        for (int k = 0; k < 8; k++) {
            int nx = cx + DX[k], nz = cz + DZ[k], n = nz * gw + nx;
            if (nx < 0 || nz < 0 || nx >= gw || nz >= gh || !area[n] || (k > 3 && (!area[cz * gw + nx] || !area[nz * gw + cx]))) continue;
            float d = cost[c] + (k > 3 ? 1.4142f : 1);
            if (d < cost[n]) { cost[n] = d; prev[n] = c; open.push({d + left(n), n}); }
        }
    }
    std::vector<V3> all{end};
    for (int c = prev[to]; c >= 0 && c != from; c = prev[c]) all.push_back(middle(c));
    std::reverse(all.begin(), all.end());
    // 拉直：能直走就不留中间的拐点
    std::vector<V3> path;
    V3 at{x, 0, z};
    for (size_t i = 0; i + 1 < all.size(); i++) if (!clear(at, all[i + 1])) { path.push_back(all[i]); at = all[i]; }
    path.push_back(end);
    return path;
}
