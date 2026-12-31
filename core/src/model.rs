//! 读 glb、gltf 模型，变成和场景包一样的顶点、材质、贴图。带骨骼的摆成没有动作时的样子，动作不读。
//! 模型可能是别人做的：每个编号、每段数据都先查在不在范围里，坏了就回一句哪里不对
use crate::Result;
use crate::math::*;
use crate::picture::Picture;
use crate::scene::*;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

/// 一种材质一块
pub struct Piece {
    pub first: usize,
    pub count: usize,
    pub mat: usize,
}
pub struct Model {
    pub verts: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub pieces: Vec<Piece>,
    /// tex 是 images 里的第几张
    pub materials: Vec<Material>,
    pub images: Vec<SceneTexture>,
    /// 占的方框
    pub lo: V3,
    pub hi: V3,
    /// 有什么没照原样来，「；」开头
    pub note: String,
}

// ───── 文件里写的，只列用得到的 ─────
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Doc {
    scene: Option<usize>,
    scenes: Vec<SceneList>,
    nodes: Vec<Node>,
    meshes: Vec<Mesh>,
    skins: Vec<Skin>,
    accessors: Vec<Accessor>,
    buffer_views: Vec<View>,
    buffers: Vec<Buffer>,
    images: Vec<Image>,
    textures: Vec<TextureRef>,
    samplers: Vec<Sampler>,
    materials: Vec<Mat_>,
    extensions_required: Vec<String>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct SceneList {
    nodes: Vec<usize>,
}
#[derive(Deserialize)]
#[serde(default)]
struct Node {
    children: Vec<usize>,
    mesh: Option<usize>,
    skin: Option<usize>,
    matrix: Option<[f32; 16]>,
    translation: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
    weights: Vec<f32>,
}
impl Default for Node {
    fn default() -> Node {
        Node { children: vec![], mesh: None, skin: None, matrix: None, translation: [0.; 3], rotation: [0., 0., 0., 1.], scale: [1.; 3], weights: vec![] }
    }
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Mesh {
    primitives: Vec<Primitive>,
    weights: Vec<f32>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Primitive {
    attributes: BTreeMap<String, usize>,
    indices: Option<usize>,
    material: Option<usize>,
    mode: Option<u32>,
    targets: Vec<BTreeMap<String, usize>>,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Skin {
    joints: Vec<usize>,
    inverse_bind_matrices: Option<usize>,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Accessor {
    buffer_view: Option<usize>,
    byte_offset: usize,
    component_type: u32,
    count: usize,
    #[serde(rename = "type")]
    kind: String,
    normalized: bool,
    sparse: Option<Sparse>,
}
#[derive(Deserialize)]
struct Sparse {
    count: usize,
    indices: SparsePart,
    values: SparsePart,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SparsePart {
    buffer_view: usize,
    #[serde(default)]
    byte_offset: usize,
    #[serde(default)]
    component_type: u32,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct View {
    buffer: usize,
    byte_offset: usize,
    byte_length: usize,
    byte_stride: usize,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Buffer {
    uri: Option<String>,
    byte_length: usize,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Image {
    uri: Option<String>,
    buffer_view: Option<usize>,
    name: Option<String>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct TextureRef {
    source: Option<usize>,
    sampler: Option<usize>,
}
#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Sampler {
    wrap_s: u32,
    wrap_t: u32,
}
impl Default for Sampler {
    fn default() -> Sampler {
        Sampler { wrap_s: REPEAT, wrap_t: REPEAT }
    }
}
#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Mat_ {
    pbr_metallic_roughness: Pbr,
    emissive_factor: [f32; 3],
    emissive_texture: Option<Value>,
    alpha_mode: String,
    alpha_cutoff: f32,
    double_sided: bool,
    extensions: MatExt,
}
impl Default for Mat_ {
    fn default() -> Mat_ {
        Mat_ {
            pbr_metallic_roughness: Pbr::default(),
            emissive_factor: [0.; 3],
            emissive_texture: None,
            alpha_mode: "OPAQUE".into(),
            alpha_cutoff: 0.5,
            double_sided: false,
            extensions: MatExt::default(),
        }
    }
}
#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Pbr {
    #[serde(alias = "diffuseFactor")]
    base_color_factor: [f32; 4],
    #[serde(alias = "diffuseTexture")]
    base_color_texture: Option<TexInfo>,
}
impl Default for Pbr {
    fn default() -> Pbr {
        Pbr { base_color_factor: [1.; 4], base_color_texture: None }
    }
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct MatExt {
    #[serde(rename = "KHR_materials_unlit")]
    unlit: Option<Value>,
    #[serde(rename = "KHR_materials_pbrSpecularGlossiness")]
    old: Option<Pbr>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TexInfo {
    index: usize,
    #[serde(default)]
    tex_coord: usize,
    #[serde(default)]
    extensions: TexExt,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct TexExt {
    #[serde(rename = "KHR_texture_transform")]
    transform: Option<Transform>,
}
#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Transform {
    offset: [f32; 2],
    rotation: f32,
    scale: [f32; 2],
    tex_coord: Option<usize>,
}
impl Default for Transform {
    fn default() -> Transform {
        Transform { offset: [0.; 2], rotation: 0., scale: [1.; 2], tex_coord: None }
    }
}

const REPEAT: u32 = 10497;
const CLAMP: u32 = 33071;
const MIRROR: u32 = 33648;
const FLOAT: u32 = 5126;
const TRIANGLES: u32 = 4;
const STRIP: u32 = 5;
const FAN: u32 = 6;

/// 一个数占几个字节；不认识的回空的
fn bytes_of(component: u32) -> Option<usize> {
    match component {
        5120 | 5121 => Some(1),
        5122 | 5123 => Some(2),
        5125 | FLOAT => Some(4),
        _ => None,
    }
}
/// 一组有几个数
fn width_of(kind: &str) -> Option<usize> {
    Some(match kind {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" | "MAT2" => 4,
        "MAT3" => 9,
        "MAT4" => 16,
        _ => return None,
    })
}
fn number(b: &[u8], component: u32, normalized: bool) -> f32 {
    let (v, most) = match (component, b) {
        (FLOAT, &[a, b, c, d]) => return f32::from_le_bytes([a, b, c, d]),
        (5120, &[a]) => (a as i8 as f32, 127.),
        (5121, &[a]) => (a as f32, 255.),
        (5122, &[a, b]) => (i16::from_le_bytes([a, b]) as f32, 32767.),
        (5123, &[a, b]) => (u16::from_le_bytes([a, b]) as f32, 65535.),
        (5125, &[a, b, c, d]) => (u32::from_le_bytes([a, b, c, d]) as f32, f32::INFINITY),
        _ => return 0.,
    };
    if normalized { v / most } else { v }
}
fn whole(b: &[u8]) -> u32 {
    b.iter().rev().fold(0, |n, &b| n << 8 | u32::from(b))
}

/// 有数据的文件：json 里写的，加上每个 buffer 装了什么
struct File {
    doc: Doc,
    data: Vec<Vec<u8>>,
}
impl File {
    fn view(&self, i: usize) -> Option<&[u8]> {
        let v = self.doc.buffer_views.get(i)?;
        self.data.get(v.buffer)?.get(v.byte_offset..v.byte_offset.checked_add(v.byte_length)?)
    }
    /// 一组占几个字节、隔多少字节一组
    fn layout(&self, a: &Accessor) -> Option<(usize, usize)> {
        let size = bytes_of(a.component_type)? * width_of(&a.kind)?;
        let stride = a.buffer_view.and_then(|v| self.doc.buffer_views.get(v)).map_or(0, |v| v.byte_stride);
        Some((size, if stride > 0 { stride } else { size }))
    }
    /// 挨个叫 each(第几组, 这一组的字节)；超出范围就停下来回空的
    fn each(&self, view: usize, at: usize, (size, stride): (usize, usize), count: usize, mut each: impl FnMut(usize, &[u8])) -> Option<()> {
        let b = self.view(view)?;
        for i in 0..count {
            let from = i.checked_mul(stride)?.checked_add(at)?;
            each(i, b.get(from..from.checked_add(size)?)?);
        }
        Some(())
    }
    /// 整个读成小数，每个点 k 个；读不出来回空的
    fn floats(&self, accessor: Option<usize>, k: usize) -> Vec<f32> {
        accessor.and_then(|i| self.try_floats(self.doc.accessors.get(i)?, k)).unwrap_or_default()
    }
    fn try_floats(&self, a: &Accessor, k: usize) -> Option<Vec<f32>> {
        if (a.buffer_view.is_none() && a.sparse.is_none()) || a.count > 20_000_000 {
            return None;
        }
        let (size, stride) = self.layout(a)?;
        let (one, width) = (bytes_of(a.component_type)?, width_of(&a.kind)?);
        let mut out = vec![if a.buffer_view.is_some() { 1. } else { 0. }; a.count * k]; // 颜色只有三个数时，透明度当 1
        if a.buffer_view.is_none() {
            out.chunks_exact_mut(k).for_each(|p| p.iter_mut().skip(width).for_each(|v| *v = 1.));
        }
        let mut put = |i: usize, b: &[u8]| {
            if let Some(p) = out.get_mut(i.saturating_mul(k)..).and_then(|p| p.get_mut(..k)) {
                p.iter_mut().zip(b.chunks_exact(one)).for_each(|(v, b)| *v = number(b, a.component_type, a.normalized));
            }
        };
        if let Some(v) = a.buffer_view {
            self.each(v, a.byte_offset, (size, stride), a.count, &mut put)?;
        }
        if let Some(s) = &a.sparse {
            let n = bytes_of(s.indices.component_type)?;
            let mut at = vec![];
            self.each(s.indices.buffer_view, s.indices.byte_offset, (n, n), s.count, |_, b| at.push(whole(b) as usize))?;
            self.each(s.values.buffer_view, s.values.byte_offset, (size, size), s.count, |i, b| put(at[i], b))?;
        }
        Some(out)
    }
    fn numbers(&self, a: &Accessor) -> Option<Vec<u32>> {
        let mut out = vec![];
        self.each(a.buffer_view?, a.byte_offset, self.layout(a)?, a.count, |_, b| out.push(whole(b)))?;
        Some(out)
    }

    /// 每个编号都指得到东西
    fn linked(&self) -> bool {
        let d = &self.doc;
        let ok = |i: Option<usize>, n: usize| i.is_none_or(|i| i < n);
        let info = |t: &Option<TexInfo>| ok(t.as_ref().map(|t| t.index), d.textures.len());
        let all = |list: &BTreeMap<String, usize>| list.values().all(|&a| a < d.accessors.len());
        let mut parents = vec![0; d.nodes.len()];
        for &c in d.nodes.iter().flat_map(|n| &n.children) {
            match parents.get_mut(c) {
                Some(n) => *n += 1,
                None => return false,
            }
        }
        parents.iter().all(|&n| n < 2)
            && ok(d.scene, d.scenes.len())
            && d.scenes.iter().flat_map(|s| &s.nodes).all(|&n| n < d.nodes.len())
            && d.nodes.iter().all(|n| ok(n.mesh, d.meshes.len()) && ok(n.skin, d.skins.len()))
            && d.skins.iter().all(|s| s.joints.iter().all(|&j| j < d.nodes.len()) && ok(s.inverse_bind_matrices, d.accessors.len()))
            && d.buffer_views.iter().all(|v| v.buffer < d.buffers.len())
            && d.images.iter().all(|i| ok(i.buffer_view, d.buffer_views.len()))
            && d.textures.iter().all(|t| ok(t.source, d.images.len()) && ok(t.sampler, d.samplers.len()))
            && d.materials
                .iter()
                .all(|m| info(&m.pbr_metallic_roughness.base_color_texture) && m.extensions.old.as_ref().is_none_or(|o| info(&o.base_color_texture)))
            && d.accessors.iter().all(|a| {
                let n = d.buffer_views.len();
                ok(a.buffer_view, n) && a.sparse.as_ref().is_none_or(|s| s.indices.buffer_view < n && s.values.buffer_view < n)
            })
            && d.meshes
                .iter()
                .flat_map(|m| &m.primitives)
                .all(|p| ok(p.indices, d.accessors.len()) && ok(p.material, d.materials.len()) && all(&p.attributes) && p.targets.iter().all(all))
    }

    /// 数据够长、个数对得上、没有绕成圈的
    fn sound(&self) -> bool {
        let d = &self.doc;
        let views = (0..d.buffer_views.len()).all(|i| self.view(i).is_some());
        let accessors = d.accessors.iter().all(|a| {
            let Some((size, stride)) = self.layout(a) else { return false };
            let long = |view: usize| d.buffer_views[view].byte_length;
            let need =
                |at: usize, stride: usize, count: usize, size: usize| at.saturating_add(stride.saturating_mul(count.saturating_sub(1))).saturating_add(size);
            a.buffer_view.is_none_or(|v| need(a.byte_offset, stride, a.count, size) <= long(v))
                && a.sparse.as_ref().is_none_or(|s| {
                    let n = match s.indices.component_type {
                        5121 => 1,
                        5123 => 2,
                        5125 => 4,
                        _ => return false,
                    };
                    let mut fits = s.count.saturating_mul(n).saturating_add(s.indices.byte_offset) <= long(s.indices.buffer_view)
                        && s.count.saturating_mul(size).saturating_add(s.values.byte_offset) <= long(s.values.buffer_view);
                    fits &= fits
                        && self.each(s.indices.buffer_view, s.indices.byte_offset, (n, n), s.count, |_, b| fits &= (whole(b) as usize) < a.count).is_some();
                    fits
                })
        });
        let meshes = d.meshes.iter().all(|m| {
            let keys = m.primitives.first().map_or(0, |p| p.targets.len());
            (m.weights.is_empty() || m.primitives.is_empty() || keys == m.weights.len())
                && m.primitives.iter().all(|p| {
                    let Some(n) = p.attributes.values().next().map(|&a| d.accessors[a].count) else { return false };
                    let same = |list: &BTreeMap<String, usize>| list.values().all(|&a| d.accessors[a].count == n);
                    n > 0
                        && p.targets.len() == keys
                        && same(&p.attributes)
                        && p.targets.iter().all(same)
                        && p.mode.unwrap_or(TRIANGLES) <= FAN
                        && self.indexed(p, n)
                })
        });
        let nodes = d.nodes.iter().all(|n| match n.mesh.and_then(|m| d.meshes[m].primitives.first()) {
            Some(p) => n.weights.is_empty() || p.targets.len() == n.weights.len(),
            None => true,
        });
        let parents = self.parents();
        let loops = (0..d.nodes.len()).any(|i| {
            let (mut at, mut steps) = (i, 0);
            while let Some(up) = parents[at] {
                (at, steps) = (up, steps + 1);
                if steps > d.nodes.len() {
                    return true;
                }
            }
            false
        });
        views && accessors && meshes && nodes && !loops && d.scenes.iter().flat_map(|s| &s.nodes).all(|&n| parents[n].is_none())
    }
    fn indexed(&self, p: &Primitive, n: usize) -> bool {
        let Some(a) = p.indices.map(|i| &self.doc.accessors[i]) else { return true };
        let plain = matches!(a.component_type, 5121 | 5123 | 5125) && a.kind == "SCALAR" && self.layout(a).is_some_and(|(size, stride)| size == stride);
        plain && (a.buffer_view.is_none() || self.numbers(a).is_some_and(|all| all.iter().all(|&i| (i as usize) < n)))
    }

    fn parents(&self) -> Vec<Option<usize>> {
        let mut up = vec![None; self.doc.nodes.len()];
        for (i, n) in self.doc.nodes.iter().enumerate() {
            n.children.iter().for_each(|&c| up[c] = Some(i));
        }
        up
    }
    /// 场景里要画的，从外到里；没有写场景就全要
    fn shown(&self) -> Vec<usize> {
        let d = &self.doc;
        let Some(s) = d.scene.or(Some(0)).and_then(|i| d.scenes.get(i)) else { return (0..d.nodes.len()).collect() };
        let mut todo: Vec<usize> = s.nodes.iter().rev().copied().collect();
        let mut out = vec![];
        while let Some(i) = todo.pop() {
            out.push(i);
            todo.extend(d.nodes[i].children.iter().rev());
        }
        out
    }
    /// 一直乘到最外层
    fn world(&self, node: usize, parents: &[Option<usize>]) -> Mat {
        let mut m = local(&self.doc.nodes[node]);
        let mut at = node;
        while let Some(up) = parents[at] {
            let p = local(&self.doc.nodes[up]).m;
            for l in m.m.chunks_exact_mut(4) {
                let (a, b, c) = (l[0], l[1], l[2]);
                for k in 0..3 {
                    l[k] = a * p[k] + b * p[4 + k] + c * p[8 + k];
                }
            }
            for k in 12..15 {
                m.m[k] += p[k];
            }
            at = up;
        }
        m
    }
}
fn local(n: &Node) -> Mat {
    if let Some(m) = n.matrix {
        return Mat { m };
    }
    let ([x, y, z, w], [sx, sy, sz], t) = (n.rotation, n.scale, n.translation);
    Mat {
        m: [
            (1. - 2. * y * y - 2. * z * z) * sx,
            (2. * x * y + 2. * z * w) * sx,
            (2. * x * z - 2. * y * w) * sx,
            0.,
            (2. * x * y - 2. * z * w) * sy,
            (1. - 2. * x * x - 2. * z * z) * sy,
            (2. * y * z + 2. * x * w) * sy,
            0.,
            (2. * x * z + 2. * y * w) * sz,
            (2. * y * z - 2. * x * w) * sz,
            (1. - 2. * x * x - 2. * y * y) * sz,
            0.,
            t[0],
            t[1],
            t[2],
            1.,
        ],
    }
}

/// glb 拆成 json 和后面的数据；不是 glb 就整个当 json
fn unpack(file: &[u8]) -> Option<(&[u8], Option<&[u8]>)> {
    if !file.starts_with(b"glTF") {
        return Some((file, None));
    }
    let u = |at: usize| file.get(at..at + 4).map(whole);
    let chunk = |at: usize, kind: u32| -> Option<&[u8]> { file.get(at + 8..(at + 8).checked_add(u(at)? as usize)?).filter(|_| u(at + 4) == Some(kind)) };
    if u(4)? != 2 || u(8)? as usize > file.len() {
        return None;
    }
    let json = chunk(12, 0x4E4F534A)?;
    let next = 20 + json.len();
    let bin = if next + 8 <= file.len() { Some(chunk(next, 0x004E4942)?) } else { None };
    Some((json, bin))
}
fn unbase64(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut have, mut bits) = (vec![], 0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        have = have << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((have >> bits) as u8);
        }
    }
    Some(out)
}
/// 网址里的 %e7%bb%bf 这种写法
fn unescape(uri: &str) -> String {
    let b = uri.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let code = (b[i] == b'%').then(|| uri.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}
/// 写在网址里的数据；不是这种写法回空的
fn inline(uri: &str) -> Option<Option<Vec<u8>>> {
    let rest = uri.strip_prefix("data:")?;
    Some(rest.split_once(',').and_then(|(_, data)| unbase64(data)))
}
/// 和模型放在一起的文件
fn beside(path: &str, uri: &str) -> String {
    let dir = path.rfind(['/', '\\']).map_or("", |at| &path[..=at]);
    format!("{dir}{}", unescape(uri))
}

/// 颜色只有不小于 0 的数
fn half(v: f32) -> u16 {
    if v.is_nan() || v <= 6.2e-5 {
        return 0;
    }
    (((v.min(65504.).to_bits() + 0x1000) >> 13) - (112 << 10)) as u16
}

/// 贴图：只要颜色那一张。同一张图、同一种铺法只要一份
#[derive(Default)]
struct Images {
    list: Vec<SceneTexture>,
    known: BTreeMap<(usize, u32, u32), usize>,
    odd: bool,
}
impl Images {
    fn get(&mut self, f: &File, path: &str, texture: usize) -> Result<usize> {
        let d = &f.doc;
        let t = &d.textures[texture];
        let (u, v) = t.sampler.map_or((REPEAT, REPEAT), |s| (d.samplers[s].wrap_s, d.samplers[s].wrap_t));
        let bad = |name: &str| format!("模型的贴图读不了，要完整的 png 或 jpg：{name}");
        let source = t.source.ok_or_else(|| bad(""))?;
        if let Some(&i) = self.known.get(&(source, u, v)) {
            return Ok(i);
        }
        let m = &d.images[source];
        let mut name = m.name.clone().unwrap_or_else(|| format!("第 {} 张", source + 1));
        let picture = match (m.buffer_view, m.uri.as_deref()) {
            (Some(view), _) => f.view(view).and_then(Picture::decode),
            (_, Some(uri)) => match inline(uri) {
                Some(data) => data.and_then(|d| Picture::decode(&d)),
                None => {
                    name = beside(path, uri);
                    let data = std::fs::read(&name).map_err(|_| format!("模型的贴图找不到：{name}"))?;
                    Picture::decode(&data)
                }
            },
            _ => None,
        };
        let mut picture = picture.ok_or_else(|| bad(&name))?;
        if picture.w().max(picture.h()) > 16384 {
            return Err(format!("模型的贴图太大，长宽最多 16384 个点：{name}"));
        }
        picture.flip(); // 和场景包一样从最下面一行开始存
        self.odd |= u == MIRROR || v == MIRROR || (u == CLAMP) != (v == CLAMP);
        self.list.push(SceneTexture { w: picture.w(), h: picture.h(), repeat: !(u == CLAMP && v == CLAMP), nearest: false, pixels: Pixels::Loaded(picture) });
        self.known.insert((source, u, v), self.list.len() - 1);
        Ok(self.list.len() - 1)
    }
}

/// 读材质；整个都镂空了的回空的
fn material(f: &File, path: &str, mat: Option<usize>, images: &mut Images) -> Result<Option<Material>> {
    let mut q = Material {
        tex: None,
        lit: true,
        side: 0,
        transparent: false,
        cut: false,
        anim: 0,
        color: v4(1., 1., 1., 1.),
        emissive: V4::default(),
        uv: v4(1., 1., 0., 0.),
    };
    let Some(m) = mat.map(|i| &f.doc.materials[i]) else { return Ok(Some(q)) };
    let base = m.extensions.old.as_ref().unwrap_or(&m.pbr_metallic_roughness);
    let (c, e) = (base.base_color_factor, m.emissive_factor);
    q.tex = base.base_color_texture.as_ref().map(|t| images.get(f, path, t.index)).transpose()?;
    q.lit = m.extensions.unlit.is_none();
    q.side = if m.double_sided { 2 } else { 0 };
    q.color = v4(c[0], c[1], c[2], 1.);
    if m.emissive_texture.is_none() {
        q.emissive = v4(e[0], e[1], e[2], 0.); // 发光贴图不支持，当作不发光
    }
    match m.alpha_mode.as_str() {
        "BLEND" if c[3] < 1. => {
            q.transparent = true;
            q.color.w = c[3];
        }
        "BLEND" if q.tex.is_some() => q.emissive.w = 0.5, // 半透明的贴图当作镂空
        "MASK" if q.tex.is_some() => q.emissive.w = (m.alpha_cutoff / c[3].max(0.001)).max(0.01),
        "MASK" if m.pbr_metallic_roughness.base_color_factor[3] < m.alpha_cutoff => return Ok(None),
        _ => {}
    }
    Ok(Some(q))
}

/// 读进来的一块：每个点在哪、朝哪、贴图在哪，和三角形
struct Raw {
    put: Vec<V3>,
    /// 没有法线的是空的
    up: Vec<V3>,
    look: Vec<Vertex>,
    tri: Vec<u32>,
}

fn triangles(f: &File, p: &Primitive, n: usize) -> Option<Vec<u32>> {
    let list: Vec<u32> = match p.indices.map(|i| (i, &f.doc.accessors[i])) {
        None => (0..n as u32).collect(),
        Some((i, a)) => {
            let list = if a.sparse.is_some() { f.floats(Some(i), 1).into_iter().map(|v| v as u32).collect() } else { f.numbers(a)? };
            if list.len() != a.count {
                return None;
            }
            list
        }
    };
    let mode = p.mode.unwrap_or(TRIANGLES);
    let tri: Vec<u32> = if mode == TRIANGLES {
        list[..list.len() / 3 * 3].to_vec()
    } else {
        (0..list.len().saturating_sub(2))
            .flat_map(|i| match (mode == FAN, i % 2) {
                (true, _) => [0, i + 1, i + 2],
                (_, 0) => [i, i + 1, i + 2],
                _ => [i + 1, i, i + 2],
            })
            .map(|k| list[k])
            .collect()
    };
    tri.iter().all(|&i| (i as usize) < n).then_some(tri)
}

fn read_piece(f: &File, node: &Node, mesh: &Mesh, p: &Primitive, own: Mat, bones: &[Mat], path: &str) -> Result<Option<Raw>> {
    let broken = || format!("模型的数据不完整：{path}");
    let get = |name: &str| p.attributes.get(name).copied();
    let Some(pos) = get("POSITION") else { return Ok(None) };
    let n = f.doc.accessors[pos].count;
    let view = p.material.map(|m| &f.doc.materials[m]).and_then(|m| m.extensions.old.as_ref().unwrap_or(&m.pbr_metallic_roughness).base_color_texture.as_ref());
    let turn = view.and_then(|v| v.extensions.transform.as_ref());
    let set = turn.and_then(|t| t.tex_coord).or(view.map(|v| v.tex_coord)).unwrap_or(0);
    let (mut at, mut nrm) = (f.floats(Some(pos), 3), f.floats(get("NORMAL"), 3));
    let (col, uv) = (f.floats(get("COLOR_0"), 4), f.floats(get(&format!("TEXCOORD_{set}")), 2));
    let (joint, weight) = (f.floats(get("JOINTS_0"), 4), f.floats(get("WEIGHTS_0"), 4));
    if at.len() != n * 3 {
        return Err(broken());
    }
    // 形态键：没有动作时的那份也要加上
    let much = if node.weights.is_empty() { &mesh.weights } else { &node.weights };
    for (key, &much) in p.targets.iter().zip(much).filter(|&(_, &w)| w != 0.) {
        for (name, into) in [("POSITION", &mut at), ("NORMAL", &mut nrm)] {
            let add = f.floats(key.get(name).copied(), 3);
            if add.len() == into.len() {
                into.iter_mut().zip(add).for_each(|(v, a)| *v += a * much);
            }
        }
    }
    let mut tri = triangles(f, p, n).ok_or_else(broken)?;
    if tri.is_empty() {
        return Ok(None);
    }
    let mut out = Raw { put: Vec::with_capacity(n), up: vec![], look: Vec::with_capacity(n), tri: vec![] };
    let mut mirror = false;
    for i in 0..n {
        let mut m = own;
        if !bones.is_empty() && joint.len() == n * 4 && weight.len() == n * 4 {
            let (j, w) = (&joint[i * 4..i * 4 + 4], &weight[i * 4..i * 4 + 4]);
            let mut sum = 0.;
            m.m = [0.; 16];
            for (&j, &w) in j.iter().zip(w).filter(|&(_, &w)| w > 0.) {
                if let Some(b) = bones.get(j as usize) {
                    sum += w;
                    m.m.iter_mut().zip(b.m).for_each(|(x, b)| *x += b * w);
                }
            }
            if sum > 0. {
                m.m.iter_mut().for_each(|x| *x /= sum);
            } else {
                m = bones[(j[0] as usize).min(bones.len() - 1)]; // 漏了没绑的点跟着第一根骨头
            }
        }
        let axis = |k: usize| v3(m.m[k], m.m[k + 1], m.m[k + 2]);
        let (x, y, z) = (axis(0), axis(4), axis(8));
        let (nx, ny, nz) = (y.cross(z), z.cross(x), x.cross(y));
        if i == 0 {
            mirror = x.dot(nx) < 0.;
        }
        let o = m.point(v3(at[i * 3], at[i * 3 + 1], at[i * 3 + 2]));
        if !(o.x + o.y + o.z).is_finite() {
            return Err(format!("模型里有坏掉的点：{path}"));
        }
        out.put.push(o);
        if nrm.len() == n * 3 {
            out.up.push((nx * nrm[i * 3] + ny * nrm[i * 3 + 1] + nz * nrm[i * 3 + 2]) * (if mirror { -1. } else { 1. }));
        }
        let mut t = if uv.len() == n * 2 { [uv[i * 2], uv[i * 2 + 1]] } else { [0.; 2] };
        if let Some(k) = turn {
            let (x, y, c, s) = (t[0] * k.scale[0], t[1] * k.scale[1], k.rotation.cos(), k.rotation.sin());
            t = [x * c + y * s + k.offset[0], y * c - x * s + k.offset[1]];
        }
        let c = |k: usize| half(if col.len() == n * 4 { col[i * 4 + k] } else { 1. });
        out.look.push(Vertex { pos: [0.; 3], nrm: [0; 4], uv: [t[0], 1. - t[1]], col: [c(0), c(1), c(2), 0] }); // gltf 的图从最上面一行算起
    }
    if mirror {
        tri.chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
    }
    out.tri = tri;
    Ok(Some(out))
}

impl Raw {
    fn vertex(&self, i: u32, face: V3) -> Vertex {
        let (q, o) = (face.normalize(), self.put[i as usize]);
        Vertex { pos: [o.x, o.y, o.z], nrm: [snorm(q.x * 32767.), snorm(q.y * 32767.), snorm(q.z * 32767.), 0], ..self.look[i as usize] }
    }
}

fn open(path: &str) -> Result<File> {
    let unreadable = || format!("不是能读的 glb 或 gltf：{path}");
    let broken = || format!("模型的数据不完整：{path}");
    let bytes = std::fs::read(path).map_err(|_| format!("没有这个文件：{path}"))?;
    let (json, bin) = unpack(&bytes).ok_or_else(unreadable)?;
    let doc: Doc = serde_json::from_slice(json).map_err(|_| unreadable())?;
    let mut f = File { doc, data: vec![] };
    if !f.linked() {
        return Err(unreadable());
    }
    for need in &f.doc.extensions_required {
        if need.contains("compression") {
            return Err(format!("压缩过的模型读不了，导出时关掉压缩：{need}"));
        }
        if need != "KHR_mesh_quantization" && need != "KHR_texture_transform" && !need.starts_with("KHR_materials_") {
            return Err(format!("模型一定要用这个功能，还不支持：{need}"));
        }
    }
    for (i, b) in f.doc.buffers.iter().enumerate() {
        let data = match b.uri.as_deref() {
            None if i == 0 => bin.map(<[u8]>::to_vec),
            None => None,
            Some(uri) => inline(uri).unwrap_or_else(|| std::fs::read(beside(path, uri)).ok()),
        };
        f.data.push(data.filter(|d| d.len() >= b.byte_length).ok_or_else(broken)?);
    }
    if f.sound() { Ok(f) } else { Err(broken()) }
}

pub fn load_model(path: &str) -> Result<Model> {
    if !Path::new(path).exists() {
        return Err(format!("没有这个文件：{path}"));
    }
    let f = open(path)?;
    let parents = f.parents();
    let mut to = Model { verts: vec![], indices: vec![], pieces: vec![], materials: vec![], images: vec![], lo: EMPTY.0, hi: EMPTY.1, note: String::new() };
    let mut images = Images::default();
    let mut mats: BTreeMap<Option<usize>, Option<usize>> = BTreeMap::new(); // 用过的材质 → to.materials 里的第几个
    let mut faces: BTreeMap<Option<usize>, Vec<u32>> = BTreeMap::new(); // 一种材质的三角形
    let mut skipped = 0;
    for i in f.shown() {
        let node = &f.doc.nodes[i];
        let Some(mesh) = node.mesh.map(|m| &f.doc.meshes[m]) else { continue };
        let (mut own, mut bones) = (Mat::ONE, vec![]);
        match node.skin.map(|s| &f.doc.skins[s]) {
            None => own = f.world(i, &parents),
            // 带骨骼的不看自己的位置，每个点跟着骨头走；摆的是没有动作时的样子
            Some(skin) => {
                let back = f.floats(skin.inverse_bind_matrices, 16);
                for (k, &joint) in skin.joints.iter().enumerate() {
                    let bind = back.get(k * 16..k * 16 + 16).and_then(|b| b.try_into().ok()).map_or(Mat::ONE, |m| Mat { m });
                    bones.push(f.world(joint, &parents) * bind);
                }
            }
        }
        for p in &mesh.primitives {
            if !matches!(p.mode.unwrap_or(TRIANGLES), TRIANGLES | STRIP | FAN) {
                skipped += 1;
                continue;
            }
            if let std::collections::btree_map::Entry::Vacant(slot) = mats.entry(p.material) {
                slot.insert(material(&f, path, p.material, &mut images)?.map(|q| {
                    to.materials.push(q);
                    to.materials.len() - 1
                }));
            }
            if mats[&p.material].is_none() {
                continue;
            }
            let Some(raw) = read_piece(&f, node, mesh, p, own, &bones, path)? else { continue };
            let out = faces.entry(p.material).or_default();
            if raw.up.is_empty() {
                // 没有法线的，每个面单独算，边才是硬的
                for t in raw.tri.chunks_exact(3) {
                    let q = [0, 1, 2].map(|k| raw.put[t[k] as usize]);
                    for &i in t {
                        out.push(to.verts.len() as u32);
                        to.verts.push(raw.vertex(i, (q[1] - q[0]).cross(q[2] - q[0])));
                    }
                }
            } else {
                // 几块共用一份顶点的，只留这一块用到的
                let mut now = vec![None; raw.put.len()];
                for &i in &raw.tri {
                    out.push(*now[i as usize].get_or_insert_with(|| {
                        to.verts.push(raw.vertex(i, raw.up[i as usize]));
                        to.verts.len() as u32 - 1
                    }));
                }
            }
            for &i in &raw.tri {
                let a = raw.put[i as usize];
                (to.lo, to.hi) = (to.lo.min(a), to.hi.max(a));
            }
        }
    }
    for (mat, tri) in faces {
        if let Some(mat) = mats[&mat] {
            to.pieces.push(Piece { first: to.indices.len(), count: tri.len(), mat });
            to.indices.extend(tri);
        }
    }
    if to.pieces.is_empty() {
        return Err(format!("模型里没有三角形：{path}"));
    }
    if images.odd {
        to.note += "；贴图要镜像着铺或只铺一个方向，这里当作普通的平铺";
    }
    if skipped > 0 {
        to.note += &format!("；{skipped} 块点和线没放进来");
    }
    to.images = images.list;
    Ok(to)
}

/// 只要第一块网格的形状，不看材质和摆在哪：角色用
pub struct Shape {
    pub pos: Vec<V3>,
    pub nrm: Vec<V3>,
    pub uv: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}
pub fn load_shape(path: &str) -> Result<Shape> {
    let f = open(path)?;
    let p = f.doc.meshes.first().and_then(|m| m.primitives.first()).ok_or_else(|| format!("模型里没有三角形：{path}"))?;
    let get = |name: &str, k: usize| f.floats(p.attributes.get(name).copied(), k);
    let points = |name: &str| get(name, 3).chunks_exact(3).map(|p| v3(p[0], p[1], p[2])).collect::<Vec<_>>();
    let pos = points("POSITION");
    let (mut nrm, mut uv) = (points("NORMAL"), get("TEXCOORD_0", 2).chunks_exact(2).map(|p| [p[0], p[1]]).collect::<Vec<_>>());
    nrm.resize(pos.len(), V3::default());
    uv.resize(pos.len(), [0.; 2]);
    let indices = triangles(&f, p, pos.len()).filter(|t| !t.is_empty()).ok_or_else(|| format!("模型的数据不完整：{path}"))?;
    Ok(Shape { pos, nrm, uv, indices })
}
