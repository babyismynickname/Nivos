#include "model.h"
#include "cgltf.h"
#include <cstdlib>
#include <cstring>
#include <map>
#include <tuple>
#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <objbase.h>
#include <wincodec.h>
#endif

// 模型里的贴图多半是 jpg，SDL 只会读 png，其他的交给 Windows 自带的解码
static SDL_Surface *decode(const void *data, size_t size) {
    // 只有前半截的图也解得开，剩下的是黑的：先看有没有结尾
    const Uint8 *head = (const Uint8 *)data, *tail = head + size;
    if (size > 4 && head[0] == 0xff && head[1] == 0xd8) for (head += 2; tail - head > 4 && head[0] == 0xff && head[1] != 0xda;) head += 2 + (head[2] << 8 | head[3]); // 跳过前面的附加信息，里面的小图自己也有结尾
    const Uint8 *kind = (const Uint8 *)data;
    auto ends = [&](std::initializer_list<Uint8> mark) { return head < tail && std::search(head, tail, mark.begin(), mark.end()) != tail; };
    if (size > 8 && ((kind[0] == 0x89 && kind[1] == 'P' && !ends({'I', 'E', 'N', 'D'})) || (kind[0] == 0xff && kind[1] == 0xd8 && !ends({0xff, 0xd9})))) return nullptr;
    if (SDL_Surface *s = SDL_LoadPNG_IO(SDL_IOFromConstMem(data, size), true)) {
        SDL_Surface *c = SDL_ConvertSurface(s, SDL_PIXELFORMAT_RGBA32);
        SDL_DestroySurface(s);
        return c;
    }
    SDL_ClearError();
    SDL_Surface *out = nullptr;
#ifdef _WIN32
    IWICImagingFactory *f = nullptr;
    IWICStream *s = nullptr;
    IWICBitmapDecoder *d = nullptr;
    IWICBitmapFrameDecode *p = nullptr;
    IWICBitmapSource *c = nullptr;
    UINT w = 0, h = 0;
    (void)CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    if (SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&f))) && SUCCEEDED(f->CreateStream(&s)) && SUCCEEDED(s->InitializeFromMemory((BYTE *)data, (DWORD)size)) &&
        SUCCEEDED(f->CreateDecoderFromStream(s, nullptr, WICDecodeMetadataCacheOnDemand, &d)) && SUCCEEDED(d->GetFrame(0, &p)) && SUCCEEDED(WICConvertBitmapSource(GUID_WICPixelFormat32bppRGBA, p, &c)) && SUCCEEDED(c->GetSize(&w, &h))) {
        out = SDL_CreateSurface((int)w, (int)h, SDL_PIXELFORMAT_RGBA32);
        if (out && FAILED(c->CopyPixels(nullptr, out->pitch, out->pitch * h, (BYTE *)out->pixels))) { SDL_DestroySurface(out); out = nullptr; }
    }
    for (IUnknown *u : std::initializer_list<IUnknown *>{c, p, d, s, f}) if (u) u->Release();
#endif
    return out;
}

static Uint16 half(float v) { // 颜色只有不小于 0 的数
    if (!(v > 6.2e-5f)) return 0;
    v = std::min(v, 65504.f);
    Uint32 b;
    std::memcpy(&b, &v, 4);
    return Uint16(((b + 0x1000) >> 13) - (112 << 10));
}

std::string loadModel(const std::string &path, Model &to) {
    cgltf_options opt{};
    // 路径里有中文，用 SDL 开文件
    opt.file.read = [](const cgltf_memory_options *, const cgltf_file_options *, const char *p, cgltf_size *n, void **data) { size_t k = 0; *data = SDL_LoadFile(p, &k); if (*data && *n && k < *n) { SDL_free(*data); *data = nullptr; } if (!*n) *n = k; return *data ? cgltf_result_success : cgltf_result_file_not_found; };
    opt.file.release = [](const cgltf_memory_options *, const cgltf_file_options *, void *data) { SDL_free(data); };
    if (!SDL_GetPathInfo(path.c_str(), nullptr)) return "没有这个文件：" + path;
    struct Free { cgltf_data *g = nullptr; ~Free() { if (g) cgltf_free(g); } } own;
    if (cgltf_parse_file(&opt, path.c_str(), &own.g) != cgltf_result_success) return "不是能读的 glb 或 gltf：" + path;
    cgltf_data *g = own.g;
    for (size_t i = 0; i < g->extensions_required_count; i++) {
        const std::string need = g->extensions_required[i];
        if (need.find("compression") != need.npos) return "压缩过的模型读不了，导出时关掉压缩：" + need;
        if (need != "KHR_mesh_quantization" && need != "KHR_texture_transform" && need.rfind("KHR_materials_", 0)) return "模型一定要用这个功能，还不支持：" + need;
    }
    for (size_t i = 0; i < g->buffers_count; i++) if (g->buffers[i].uri) cgltf_decode_string(g->buffers[i].uri); // 网址里的 \u7eff 这种写法
    for (size_t i = 0; i < g->images_count; i++) if (g->images[i].uri) cgltf_decode_string(g->images[i].uri);
    const std::string broken = "模型的数据不完整：" + path;
    if (cgltf_load_buffers(&opt, g, path.c_str()) != cgltf_result_success || cgltf_validate(g) != cgltf_result_success) return broken;
    for (size_t i = 0; i < g->buffers_count; i++) if (!g->buffers[i].data) return broken;

    // 贴图：只要颜色那一张
    std::map<std::tuple<const cgltf_image *, int, int>, int> images; // 同一张图、同一种铺法只要一份
    std::string bad;
    auto image = [&](const cgltf_texture *t) {
        if (!t) return -1;
        const cgltf_image *m = t->image;
        const auto u = t->sampler ? t->sampler->wrap_s : cgltf_wrap_mode_repeat, v = t->sampler ? t->sampler->wrap_t : cgltf_wrap_mode_repeat;
        if (auto it = images.find({m, u, v}); it != images.end()) return it->second;
        SDL_Surface *s = nullptr;
        std::string name = !m ? "" : m->name ? m->name : "第 " + std::to_string(m - g->images + 1) + " 张";
        if (m && m->buffer_view) s = decode(cgltf_buffer_view_data(m->buffer_view), m->buffer_view->size);
        else if (m && m->uri && !std::strncmp(m->uri, "data:", 5)) {
            const char *comma = std::strchr(m->uri, ',');
            const size_t len = comma ? std::strlen(comma + 1) : 0, n = len / 4 * 3 - (len > 1 && comma[len] == '=') - (len > 1 && comma[len - 1] == '=');
            void *data = nullptr;
            if (len && cgltf_load_buffer_base64(&opt, n, comma + 1, &data) == cgltf_result_success) { s = decode(data, n); std::free(data); }
        } else if (m && m->uri) {
            name = m->uri;
            name.resize(cgltf_decode_uri(name.data()));
            name = path.substr(0, path.find_last_of("/\\") + 1) + name;
            size_t n = 0;
            void *data = SDL_LoadFile(name.c_str(), &n);
            if (!data) { bad = "模型的贴图找不到：" + name; return -1; }
            s = decode(data, n);
            SDL_free(data);
        }
        if (!s) { bad = "模型的贴图读不了，要完整的 png 或 jpg：" + name; return -1; }
        if (s->w > 16384 || s->h > 16384) { SDL_DestroySurface(s); bad = "模型的贴图太大，长宽最多 16384 个点：" + name; return -1; }
        SDL_FlipSurface(s, SDL_FLIP_VERTICAL);
        const auto E = cgltf_wrap_mode_clamp_to_edge, M = cgltf_wrap_mode_mirrored_repeat;
        if (u == M || v == M || (u == E) != (v == E)) to.note = "；贴图要镜像着铺或只铺一个方向，这里当作普通的平铺";
        to.images.push_back({s->w, s->h, !(u == E && v == E), 0, nullptr, 0, s});
        return images[{m, u, v}] = (int)to.images.size() - 1;
    };
    // 整个读成小数，每个点 k 个；读不出来回空的
    auto read = [](const cgltf_accessor *a, size_t k) {
        std::vector<float> all, out;
        if (!a || (!a->buffer_view && !a->is_sparse) || a->count > 20000000) return out;
        const size_t each = cgltf_num_components(a->type);
        all.resize(a->count * each);
        if (cgltf_accessor_unpack_floats(a, all.data(), all.size()) != all.size()) return out;
        out.assign(a->count * k, 1.f); // 颜色只有三个数时，透明度当 1
        for (size_t i = 0; i < a->count; i++) for (size_t c = 0; c < std::min(k, each); c++) out[i * k + c] = all[i * each + c];
        return out;
    };

    // 只要默认场景里的
    std::vector<const cgltf_node *> nodes;
    const cgltf_scene *shown = g->scene ? g->scene : g->scenes_count ? g->scenes : nullptr;
    auto walk = [&](auto &self, const cgltf_node *n) -> void { nodes.push_back(n); for (size_t i = 0; i < n->children_count; i++) self(self, n->children[i]); };
    if (shown) for (size_t i = 0; i < shown->nodes_count; i++) walk(walk, shown->nodes[i]);
    else for (size_t i = 0; i < g->nodes_count; i++) nodes.push_back(&g->nodes[i]);

    std::map<const cgltf_material *, std::vector<Uint32>> faces; // 一种材质的三角形
    std::map<const cgltf_material *, int> mats;
    int skipped = 0;
    to.lo = {1e9f, 1e9f, 1e9f};
    to.hi = to.lo * -1;
    for (const cgltf_node *node : nodes) {
        if (!node->mesh) continue;
        Mat own_;
        std::vector<Mat> bones;
        if (!node->skin) cgltf_node_transform_world(node, own_.m);
        else { // 带骨骼的不看自己的位置，每个点跟着骨头走；摆的是没有动作时的样子
            const auto back = read(node->skin->inverse_bind_matrices, 16);
            for (size_t i = 0; i < node->skin->joints_count; i++) {
                Mat world, bind;
                cgltf_node_transform_world(node->skin->joints[i], world.m);
                if (back.size() >= (i + 1) * 16) std::memcpy(bind.m, &back[i * 16], sizeof bind.m);
                bones.push_back(world * bind);
            }
        }
        for (size_t pi = 0; pi < node->mesh->primitives_count; pi++) {
            const cgltf_primitive &p = node->mesh->primitives[pi];
            const bool strip = p.type == cgltf_primitive_type_triangle_strip, fan = p.type == cgltf_primitive_type_triangle_fan;
            if (p.type != cgltf_primitive_type_triangles && !strip && !fan) { skipped++; continue; }
            const cgltf_material *mat = p.material;
            const cgltf_texture_view *view = !mat ? nullptr : mat->has_pbr_specular_glossiness ? &mat->pbr_specular_glossiness.diffuse_texture : &mat->pbr_metallic_roughness.base_color_texture;
            if (!mats.count(mat)) {
                Material q{-1, 1, 0, 0, 0, 0, {1, 1, 1, 1}, {}, {1, 1, 0, 0}};
                if (mat) {
                    const float *c = mat->has_pbr_specular_glossiness ? mat->pbr_specular_glossiness.diffuse_factor : mat->pbr_metallic_roughness.base_color_factor, *e = mat->emissive_factor;
                    q.tex = image(view->texture);
                    q.lit = !mat->unlit;
                    q.side = mat->double_sided ? 2 : 0;
                    q.color = {c[0], c[1], c[2], 1};
                    if (!mat->emissive_texture.texture) q.emissive = {e[0], e[1], e[2], 0}; // 发光贴图不支持，当作不发光
                    if (mat->alpha_mode == cgltf_alpha_mode_blend && c[3] < 1) { q.transparent = 1; q.color.w = c[3]; }
                    else if (mat->alpha_mode != cgltf_alpha_mode_opaque && q.tex >= 0) q.emissive.w = mat->alpha_mode == cgltf_alpha_mode_mask ? std::max(mat->alpha_cutoff / std::max(c[3], .001f), .01f) : .5f; // 半透明的贴图当作镂空
                }
                if (!bad.empty()) return bad;
                const bool none = mat && mat->alpha_mode == cgltf_alpha_mode_mask && q.tex < 0 && mat->pbr_metallic_roughness.base_color_factor[3] < mat->alpha_cutoff; // 整个都镂空了
                mats[mat] = none ? -1 : (int)to.materials.size();
                if (!none) to.materials.push_back(q);
            }
            if (mats[mat] < 0) continue;
            auto get = [&](cgltf_attribute_type type, int set) { return cgltf_find_accessor(&p, type, set); };
            const cgltf_accessor *pos = get(cgltf_attribute_type_position, 0);
            if (!pos) continue;
            const size_t n = pos->count;
            auto at = read(pos, 3), nrm = read(get(cgltf_attribute_type_normal, 0), 3);
            const auto col = read(get(cgltf_attribute_type_color, 0), 4), uv = read(get(cgltf_attribute_type_texcoord, view ? view->has_transform && view->transform.has_texcoord ? view->transform.texcoord : view->texcoord : 0), 2);
            const auto joint = read(get(cgltf_attribute_type_joints, 0), 4), weight = read(get(cgltf_attribute_type_weights, 0), 4);
            if (at.size() != n * 3) return broken;
            // 形态键：没有动作时的那份也要加上
            const float *much = node->weights_count ? node->weights : node->mesh->weights;
            const size_t keys = std::min(p.targets_count, node->weights_count ? node->weights_count : node->mesh->weights_count);
            for (size_t k = 0; k < keys; k++) for (size_t c = 0; much[k] != 0 && c < p.targets[k].attributes_count; c++) {
                const cgltf_attribute &a = p.targets[k].attributes[c];
                auto *into = a.type == cgltf_attribute_type_position ? &at : a.type == cgltf_attribute_type_normal ? &nrm : nullptr;
                const auto add = into ? read(a.data, 3) : std::vector<float>();
                if (into && add.size() == into->size()) for (size_t i = 0; i < add.size(); i++) (*into)[i] += add[i] * much[k];
            }
            std::vector<Uint32> list, tri;
            if (!p.indices) for (size_t i = 0; i < n; i++) list.push_back((Uint32)i);
            else if (p.indices->is_sparse) for (float i : read(p.indices, 1)) list.push_back((Uint32)i);
            else if (p.indices->buffer_view && p.indices->count < 200000000) {
                list.resize(p.indices->count);
                if (cgltf_accessor_unpack_indices(p.indices, list.data(), 4, list.size()) != list.size()) return broken;
            }
            if (p.indices && list.size() != p.indices->count) return broken;
            if (!strip && !fan) { tri = std::move(list); tri.resize(tri.size() / 3 * 3); }
            else for (size_t i = 0; i + 2 < list.size(); i++) for (size_t k : {fan ? size_t(0) : i % 2 ? i + 1 : i, fan ? i + 1 : i % 2 ? i : i + 1, i + 2}) tri.push_back(list[k]);
            for (Uint32 i : tri) if (i >= n) return broken;
            if (tri.empty()) continue;

            std::vector<Vertex> v(n);
            std::vector<V3> up(n), put(n);
            bool mirror = false;
            for (size_t i = 0; i < n; i++) {
                Mat m = own_;
                if (bones.size() && joint.size() == n * 4 && weight.size() == n * 4) {
                    float sum = 0;
                    for (float &x : m.m) x = 0;
                    for (int k = 0; k < 4; k++) { const size_t b = (size_t)joint[i * 4 + k]; const float f = weight[i * 4 + k]; if (f > 0 && b < bones.size()) { sum += f; for (int c = 0; c < 16; c++) m.m[c] += bones[b].m[c] * f; } }
                    if (sum > 0) for (float &x : m.m) x /= sum; else m = bones[std::min((size_t)joint[i * 4], bones.size() - 1)]; // 漏了没绑的点跟着第一根骨头
                }
                const V3 X{m.m[0], m.m[1], m.m[2]}, Y{m.m[4], m.m[5], m.m[6]}, Z{m.m[8], m.m[9], m.m[10]}, nx = cross(Y, Z), ny = cross(Z, X), nz = cross(X, Y);
                if (!i) mirror = dot(X, nx) < 0;
                put[i] = point(m, {at[i * 3], at[i * 3 + 1], at[i * 3 + 2]});
                if (!std::isfinite(put[i].x + put[i].y + put[i].z)) return "模型里有坏掉的点：" + path;
                if (nrm.size() == n * 3) up[i] = (nx * nrm[i * 3] + ny * nrm[i * 3 + 1] + nz * nrm[i * 3 + 2]) * (mirror ? -1.f : 1.f);
                float t[2] = {};
                if (uv.size() == n * 2) { t[0] = uv[i * 2]; t[1] = uv[i * 2 + 1]; }
                if (view && view->has_transform) {
                    const auto &k = view->transform;
                    const float x = t[0] * k.scale[0], y = t[1] * k.scale[1], C = std::cos(k.rotation), S = std::sin(k.rotation);
                    t[0] = x * C + y * S + k.offset[0]; t[1] = y * C - x * S + k.offset[1];
                }
                v[i].uv[0] = t[0]; v[i].uv[1] = 1 - t[1]; // gltf 的图从最上面一行算起
                for (int k = 0; k < 3; k++) v[i].col[k] = half(col.size() == n * 4 ? col[i * 4 + k] : 1);
            }
            if (mirror) for (size_t i = 0; i < tri.size(); i += 3) std::swap(tri[i + 1], tri[i + 2]);
            auto keep = [&](size_t i, V3 face) {
                Vertex a = v[i];
                const V3 q = normalize(face), o = put[i];
                a.pos[0] = o.x; a.pos[1] = o.y; a.pos[2] = o.z;
                a.nrm[0] = (Sint16)std::lround(q.x * 32767); a.nrm[1] = (Sint16)std::lround(q.y * 32767); a.nrm[2] = (Sint16)std::lround(q.z * 32767);
                to.verts.push_back(a);
            };
            auto &out = faces[mat];
            if (nrm.size() == n * 3) { // 几块共用一份顶点的，只留这一块用到的
                std::vector<int> now(n, -1);
                for (Uint32 i : tri) { if (now[i] < 0) { now[i] = (int)to.verts.size(); keep(i, up[i]); } out.push_back((Uint32)now[i]); }
            }
            else for (size_t i = 0; i < tri.size(); i++) { // 没有法线的，每个面单独算，边才是硬的
                const Uint32 *q = &tri[i / 3 * 3];
                out.push_back((Uint32)to.verts.size());
                keep(tri[i], cross(put[q[1]] - put[q[0]], put[q[2]] - put[q[0]]));
            }
            for (Uint32 i : tri) { const V3 a = put[i]; to.lo = {std::min(to.lo.x, a.x), std::min(to.lo.y, a.y), std::min(to.lo.z, a.z)}; to.hi = {std::max(to.hi.x, a.x), std::max(to.hi.y, a.y), std::max(to.hi.z, a.z)}; }
        }
    }
    for (auto &[mat, tri] : faces) {
        to.pieces.push_back({(Uint32)to.indices.size(), (Uint32)tri.size(), mats[mat]});
        to.indices.insert(to.indices.end(), tri.begin(), tri.end());
    }
    if (to.pieces.empty()) return "模型里没有三角形：" + path;
    if (skipped) to.note += "；" + std::to_string(skipped) + " 块点和线没放进来";
    return "";
}
