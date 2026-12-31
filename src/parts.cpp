// 场景里有哪些东西：照来源把网格分成一件一件，再合成一样一样
#include "scene.h"
#include <cctype>
#include <map>
#include <numeric>
#include <string_view>
#include <unordered_map>

constexpr std::string_view SEP = " ← "; // 来源里从里到外隔开每一层

std::string brief(std::string who) {
    size_t at = 0;
    for (int k = 0; k < 3 && at != who.npos; k++) at = who.find(SEP, k ? at + 1 : 0);
    if (at != who.npos) who.resize(at);
    return who;
}

const std::vector<Part> &Scene::parts() const {
    if (!parts_.empty() || origins.empty()) return parts_;
    first_.assign(draws.size(), -1);
    for (size_t k = 0; k < origins.size(); k++) {
        const Origin &o = origins[k];
        const Draw &d = draws[o.draw];
        const bool last = k + 1 == origins.size() || origins[k + 1].draw != o.draw;
        const Uint32 from = d.firstIndex + o.first * 3, to = last ? d.firstIndex + d.indexCount : d.firstIndex + origins[k + 1].first * 3;
        if (first_[o.draw] < 0) first_[o.draw] = (int)parts_.size();
        V3 lo{1e9f, 1e9f, 1e9f}, hi = lo * -1;
        auto grow = [](V3 &lo, V3 &hi, V3 p) { lo = {std::min(lo.x, p.x), std::min(lo.y, p.y), std::min(lo.z, p.z)}; hi = {std::max(hi.x, p.x), std::max(hi.y, p.y), std::max(hi.z, p.z)}; };
        for (Uint32 i = from; i < to; i++) { const float *p = verts[d.vertexOffset + indices[i]].pos; grow(lo, hi, {p[0], p[1], p[2]}); }
        for (int c = 0; c < (int)d.instanceCount; c++) {
            const auto &m = instances[d.firstInstance + c].row;
            Part p{o.draw, c, from, to, false, {1e9f, 1e9f, 1e9f}, {-1e9f, -1e9f, -1e9f}, &o};
            for (int q = 0; q < 8; q++) {
                const V3 a{q & 1 ? hi.x : lo.x, q & 2 ? hi.y : lo.y, q & 4 ? hi.z : lo.z};
                V3 at{m[0][0] * a.x + m[0][1] * a.y + m[0][2] * a.z + m[0][3], m[1][0] * a.x + m[1][1] * a.y + m[1][2] * a.z + m[1][3], m[2][0] * a.x + m[2][1] * a.y + m[2][2] * a.z + m[2][3]};
                if (d.attach == SPIN) at = at + spin;
                if (d.attach == DROPS) at = at + V3{sprayX, 1.2f, sprayZ};
                grow(p.lo, p.hi, at);
            }
            if (auto it = hidden.find({o.draw, from, c}); it != hidden.end()) { p.gone = true; p.lo = it->second.first; p.hi = it->second.second; }
            parts_.push_back(p);
        }
    }
    return parts_;
}

V3 Scene::corner(const Part &p, Uint32 k) const {
    const Draw &d = draws[p.draw];
    const auto &m = instances[d.firstInstance + p.copy].row;
    const float *o = verts[d.vertexOffset + indices[k]].pos;
    return {m[0][0] * o[0] + m[0][1] * o[1] + m[0][2] * o[2] + m[0][3], m[1][0] * o[0] + m[1][1] * o[1] + m[1][2] * o[2] + m[1][3], m[2][0] * o[0] + m[2][1] * o[1] + m[2][2] * o[2] + m[2][3]};
}

int Scene::partAt(int draw, int triangle, int copy) const {
    const Origin *o = originOf(draw, triangle);
    if (!o || parts().empty()) return -1;
    const int first = first_[draw];
    return first + int(o - parts_[first].by) * (int)draws[draw].instanceCount + copy;
}

// 来源里有没有这几个字。whole：两头要断开，免得找 tree 找到 street
static bool says(const std::string &s, const std::string &word, bool whole) {
    auto letter = [](char c) { return std::isalnum((unsigned char)c) || c == '_'; };
    for (size_t at = s.find(word); at != s.npos; at = s.find(word, at + 1)) {
        const size_t end = at + word.size();
        if (!whole || !((at && letter(s[at - 1]) && letter(word.front())) || (end < s.size() && letter(s[end]) && letter(word.back())))) return true;
    }
    return false;
}

void Scene::changed() {
    for (auto &t : things_) {
        Row r{brief(t.name), t.name, (t.lo.x + t.hi.x) / 2, (t.lo.z + t.hi.z) / 2, std::hypot(t.hi.x - t.lo.x, t.hi.z - t.lo.z) / 2, {}};
        for (int i : t.parts) r.parts.push_back({parts_[i].draw, parts_[i].from, parts_[i].copy});
        said_.push_back(std::move(r));
    }
    parts_.clear();
    things_.clear();
}

std::vector<int> Scene::choose(const Target &t, int &partly, std::string &why) const {
    std::vector<int> found;
    partly = 0;
    if (!originsWhy.empty()) { why = originsWhy; return found; }
    // 直接粘 list 打出来的：就是那一样，不多也不少
    if (t.ring) {
        auto is = [&](float x, float z, float r, const std::string &name) { return std::fabs(x - t.x) < .006f && std::fabs(z - t.z) < .006f && std::fabs(r - t.r) < .13f && name == t.word; };
        for (auto &g : things()) if (is((g.lo.x + g.hi.x) / 2, (g.lo.z + g.hi.z) / 2, std::hypot(g.hi.x - g.lo.x, g.hi.z - g.lo.z) / 2, brief(g.name))) found.insert(found.end(), g.parts.begin(), g.parts.end());
        if (!found.empty()) return found;
        for (auto row = said_.rbegin(); row != said_.rend(); ++row) { // 先前打出来的，后来被挪了、藏了
            if (!is(row->x, row->z, row->r, row->name)) continue;
            bool was = false;
            for (auto &[draw, from, copy] : row->parts) if (int i = draw >= (int)draws.size() ? -1 : partAt(draw, int(from - draws[draw].firstIndex) / 3, copy); i >= 0 && parts_[i].by->who.ends_with(row->who)) { was = true; if (!parts_[i].gone) found.push_back(i); }
            if (!was) continue; // 放进来的模型撤掉了，编号给了别的
            if (found.empty()) why = "「" + t.word + "」都已经藏掉了";
            return found;
        }
    }
    // 从严到宽，前一种一个都没有才用后一种：放进来的模型的文件名、谁做的、那一段代码
    const bool all = t.word == "*";
    auto fits = [&](const Origin &o, int how) { return how == 0 ? o.who == "place " + t.word : says(how < 3 ? o.who : o.code, t.word, how % 2); };
    int how = 0;
    while (!all && how < 4 && std::none_of(origins.begin(), origins.end(), [&](auto &o) { return fits(o, how); })) how++;
    int covered = 0;
    const Origin *last = nullptr;
    bool same = false;
    for (int i = 0; i < (int)parts().size(); i++) {
        const Part &p = parts_[i];
        if (p.by != last) { last = p.by; same = all || fits(*last, how); }
        if (!same || (p.from >= p.to && !p.gone)) continue;
        if (t.ring) {
            const float x = std::max(std::fabs(p.lo.x - t.x), std::fabs(p.hi.x - t.x)), z = std::max(std::fabs(p.lo.z - t.z), std::fabs(p.hi.z - t.z));
            if (std::hypot(x, z) > t.r + .01f) {
                partly += !p.gone && std::hypot(std::clamp(t.x, p.lo.x, p.hi.x) - t.x, std::clamp(t.z, p.lo.z, p.hi.z) - t.z) < t.r;
                continue;
            }
        }
        if (p.gone) covered++;
        else found.push_back(i);
    }
    if (found.empty()) {
        if (covered) why = "「" + t.word + "」都已经藏掉了";
        else if (!t.ring) why = "来源里没有「" + t.word + "」";
        else if (partly) why = "圈里没有完整的「" + t.word + "」，有 " + std::to_string(partly) + " 件只伸进来一部分，把圈放大些";
        else why = "圈里没有「" + t.word + "」";
    }
    return found;
}

// 从最外层的来源开始分：同一串来源、挨在一起的先算一样东西，太大就往里一层再分
const std::vector<Thing> &Scene::things() const {
    if (!things_.empty() || parts().empty()) return things_;
    constexpr float BIG = 8, CELL = .5f;
    owner_.assign(parts_.size(), -1);
    // 来源的最外面 n 层；没有那么多层就是整串
    auto outer = [&](const Origin &o, int n, bool &whole) {
        std::string_view s = o.who;
        size_t at = s.size();
        for (int k = 0; k < n && at != s.npos && at; k++) at = s.rfind(SEP, at - 1);
        whole = at == s.npos || !at;
        return whole ? s : s.substr(at + SEP.size());
    };
    auto split = [&](auto &self, const std::vector<int> &ids, int depth) -> void {
        std::map<std::string_view, std::pair<bool, std::vector<int>>> groups;
        for (int i : ids) { bool whole; auto name = outer(*parts_[i].by, depth, whole); auto &g = groups.try_emplace(name, true, std::vector<int>{}).first->second; g.first = g.first && whole; g.second.push_back(i); }
        for (auto &[name, g] : groups) {
            // 占了同一格的并到一起
            auto &in = g.second;
            std::vector<int> up(in.size());
            std::iota(up.begin(), up.end(), 0);
            auto root = [&](int a) { while (up[a] != a) a = up[a] = up[up[a]]; return a; };
            std::unordered_map<long long, int> cell;
            for (int k = 0; k < (int)in.size(); k++) {
                const Part &p = parts_[in[k]];
                for (int z = (int)std::floor(p.lo.z / CELL); z <= (int)std::floor(p.hi.z / CELL); z++) for (int x = (int)std::floor(p.lo.x / CELL); x <= (int)std::floor(p.hi.x / CELL); x++) {
                    auto [it, fresh] = cell.try_emplace((long long)z << 32 | (Uint32)x, k);
                    if (!fresh) up[root(k)] = root(it->second);
                }
            }
            std::map<int, Thing> piles;
            for (int k = 0; k < (int)in.size(); k++) {
                Thing &t = piles[root(k)];
                const Part &p = parts_[in[k]];
                t.parts.push_back(in[k]);
                t.lo = {std::min(t.lo.x, p.lo.x), std::min(t.lo.y, p.lo.y), std::min(t.lo.z, p.lo.z)};
                t.hi = {std::max(t.hi.x, p.hi.x), std::max(t.hi.y, p.hi.y), std::max(t.hi.z, p.hi.z)};
            }
            for (auto &[r, t] : piles) {
                if (!g.first && std::max(t.hi.x - t.lo.x, t.hi.z - t.lo.z) > BIG) { self(self, t.parts, depth + 1); continue; }
                for (int i : t.parts) owner_[i] = (int)things_.size();
                t.name = name;
                things_.push_back(std::move(t));
            }
        }
    };
    std::vector<int> all;
    for (int i = 0; i < (int)parts_.size(); i++) if (!parts_[i].gone && parts_[i].from < parts_[i].to) all.push_back(i);
    split(split, all, 1);
    return things_;
}