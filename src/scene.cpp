#include "scene.h"
#include <cstdio>
#include <cstdlib>
#include <cstring>

bool headless = false;
std::string appName = "程序";

void fail(const std::string &why) {
    const char *e = SDL_GetError();
    std::string s = why + (e && *e ? std::string("\n") + e : "");
    std::fprintf(stderr, "%s\n", s.c_str());
    if (!headless) SDL_ShowSimpleMessageBox(SDL_MESSAGEBOX_ERROR, (appName + "打不开").c_str(), s.c_str(), nullptr);
    std::exit(1);
}

std::vector<Uint8> readFile(const std::string &path) {
    size_t n = 0;
    void *p = SDL_LoadFile(path.c_str(), &n);
    if (!p) fail("读不到文件：" + path);
    std::vector<Uint8> v((Uint8 *)p, (Uint8 *)p + n);
    SDL_free(p);
    return v;
}

std::string asset(const std::string &name) {
    static const std::string dir = [] {
        std::string base = SDL_GetBasePath();
        for (const char *d : {"assets/", "../../assets/"})
            if (SDL_GetPathInfo((base + d).c_str(), nullptr)) return base + d;
        fail("找不到 assets 文件夹");
    }();
    return dir + name;
}

namespace {
struct Reader {
    const std::vector<Uint8> &f;
    size_t n = 0;
    const Uint8 *take(size_t k) {
        if (n + k > f.size()) fail("场景包不完整，请重新导出");
        const Uint8 *p = f.data() + n;
        n += (k + 3) & ~size_t(3);
        return p;
    }
    int i() { int v; std::memcpy(&v, take(4), 4); return v; }
    float fl() { float v; std::memcpy(&v, take(4), 4); return v; }
    V4 v4() { V4 v; v.x = fl(); v.y = fl(); v.z = fl(); v.w = fl(); return v; }
    template <class T> void append(std::vector<T> &to, size_t count) { size_t at = to.size(); to.resize(at + count); std::memcpy(to.data() + at, take(count * sizeof(T)), count * sizeof(T)); }
};
}

void Scene::load(const std::string &path) {
    file = readFile(path);
    Reader r{file};
    if (std::memcmp(r.take(4), "TOWN", 4) || r.i() != 1) fail("场景包的版本不对，请重新导出");
    textures.resize(r.i());
    for (auto &t : textures) { t.w = r.i(); t.h = r.i(); t.repeat = r.i(); t.nearest = r.i(); t.size = r.i(); t.png = r.take(t.size); }
    materials.resize(r.i());
    for (auto &m : materials) { m.tex = r.i(); m.lit = r.i(); m.side = r.i(); m.transparent = r.i(); m.cut = r.i(); m.anim = r.i(); m.color = r.v4(); m.emissive = r.v4(); m.uv = r.v4(); }
    instances.push_back({{{1, 0, 0, 0}, {0, 1, 0, 0}, {0, 0, 1, 0}}, {1, 1, 1, 1}});
    draws.resize(r.i());
    for (auto &d : draws) {
        d.mat = r.i(); d.attach = r.i(); d.flags = r.i();
        int nv = r.i(), ni = r.i(), inst = r.i();
        d.center.x = r.fl(); d.center.y = r.fl(); d.center.z = r.fl(); d.radius = r.fl();
        d.vertexOffset = (int)verts.size(); d.firstIndex = (Uint32)indices.size(); d.indexCount = ni;
        d.firstInstance = 0; d.instanceCount = 1;
        r.append(verts, nv);
        r.append(indices, ni);
        if (inst) { d.firstInstance = (Uint32)instances.size(); d.instanceCount = inst; r.append(instances, inst); }
    }
    r.append(solid, r.i());
    r.append(walk, r.i());
    spin.x = r.fl(); spin.y = r.fl(); spin.z = r.fl(); sprayX = r.fl(); sprayZ = r.fl(); extra = r.fl();
    r.append(bits, r.i());
}

bool Scene::hit(V3 o, V3 dir, float cut, V3 &at) const {
    float best = 1e9f;
    for (auto &d : draws) {
        const Material &m = materials[d.mat];
        V3 oc = d.center - o;
        float along = dot(oc, dir), r2 = d.radius * d.radius;
        // 一份网格摆很多处的小东西、花草卡片点得穿，直接落到后面的地上
        if (d.attach != STATIC || d.firstInstance || (d.flags & CARDS) || m.emissive.w > 0 || along < -d.radius || dot(oc, oc) - along * along > r2) continue;
        for (Uint32 i = d.firstIndex; i < d.firstIndex + d.indexCount; i += 3) {
            V3 p[3];
            for (int k = 0; k < 3; k++) { const float *q = verts[d.vertexOffset + indices[i + k]].pos; p[k] = {q[0], q[1], q[2]}; }
            V3 a = p[1] - p[0], b = p[2] - p[0], h = cross(dir, b), s = o - p[0], q = cross(s, a);
            float det = dot(a, h);
            if (std::fabs(det) < 1e-9f) continue;
            float u = dot(s, h) / det, v = dot(dir, q) / det, t = dot(b, q) / det;
            if (u < 0 || v < 0 || u + v > 1 || t < .1f || t >= best || (m.cut && o.y + dir.y * t > cut)) continue;
            best = t;
        }
    }
    if (best >= 1e9f) return false;
    at = o + dir * best;
    return true;
}
