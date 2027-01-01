//! 场景包：一个文件装下整个场景的网格、贴图、材质、能走和不能走的范围
use crate::Result;
use crate::math::*;
use crate::parts::{Parts, Said, Things};
use crate::picture::{Picture, read_file};
use crate::walls::Walls;
use bytemuck::{Pod, Zeroable};
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;
use std::sync::{LazyLock, OnceLock};

/// 颜色是半精度，第 4 个是摆动量
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub nrm: [i16; 4],
    pub uv: [f32; 2],
    pub col: [u16; 4],
}
const _: () = assert!(size_of::<Vertex>() == 36);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Instance {
    pub row: [[f32; 4]; 3],
    pub col: [f32; 4],
}
impl Instance {
    /// 摆在原处
    pub const STILL: Instance = Instance { row: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]], col: [1.; 4] };
    pub fn point(&self, p: [f32; 3]) -> V3 {
        let r = |m: &[f32; 4]| m[0] * p[0] + m[1] * p[1] + m[2] * p[2] + m[3];
        v3(r(&self.row[0]), r(&self.row[1]), r(&self.row[2]))
    }
}

/// 挂在什么上面：不动、跟着转轴转、喷出来的水珠
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Attach {
    Static,
    Spin,
    Drops,
}

pub const CAST: u32 = 1;
pub const RECEIVE: u32 = 2;
pub const CARDS: u32 = 4;
/// 种出来的草：倒影里不画，远处少画
pub const BLADES: u32 = 16;

#[derive(Clone)]
pub enum Pixels {
    /// 场景包里的哪一段，是 png
    Packed(Range<usize>),
    /// 临时放进来的模型的贴图
    Loaded(Picture),
}
#[derive(Clone)]
pub struct SceneTexture {
    pub w: u32,
    pub h: u32,
    pub repeat: bool,
    pub nearest: bool,
    pub pixels: Pixels,
}
#[derive(Clone, Copy)]
pub struct Material {
    pub tex: Option<usize>,
    pub lit: bool,
    /// 0 只画正面，1 只画背面，2 两面都画
    pub side: usize,
    pub transparent: bool,
    pub cut: bool,
    pub anim: i32,
    pub color: V4,
    /// w：扣像素的界线
    pub emissive: V4,
    /// 缩放 xy 偏移 zw
    pub uv: V4,
}
impl Material {
    /// 用哪种着色器：0 照常，1 镂空，2 不受光
    pub fn kind(&self) -> usize {
        if !self.lit { 2 } else { usize::from(self.cut || self.emissive.w > 0.) }
    }
}
#[derive(Clone, Copy)]
pub struct Draw {
    pub mat: usize,
    pub attach: Attach,
    pub flags: u32,
    pub first_index: u32,
    pub index_count: u32,
    pub first_instance: u32,
    pub instance_count: u32,
    pub vertex_offset: u32,
    pub center: V3,
    pub radius: f32,
}
impl Draw {
    pub fn indices(&self) -> Range<usize> {
        self.first_index as usize..(self.first_index + self.index_count) as usize
    }
    /// 只摆了一处、位置就写在顶点里的
    pub fn single(&self) -> bool {
        self.instance_count == 1 && self.first_instance == 0
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Rect {
    pub x0: f32,
    pub x1: f32,
    pub z0: f32,
    pub z1: f32,
}
impl Rect {
    /// 还什么都没装进去
    pub const EMPTY: Rect = Rect { x0: 1e9, x1: -1e9, z0: 1e9, z1: -1e9 };
    pub fn grow(&mut self, o: Rect) {
        *self = Rect { x0: self.x0.min(o.x0), x1: self.x1.max(o.x1), z0: self.z0.min(o.z0), z1: self.z1.max(o.z1) };
    }
    /// 在里面，边上不算
    pub fn has(&self, x: f32, z: f32) -> bool {
        x > self.x0 && x < self.x1 && z > self.z0 && z < self.z1
    }
}
/// 飘在空中的小片
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Bit {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub k: f32,
    pub gold: f32,
    pub col: V3,
}
/// 第 draw 块网格从第 first 个三角形起，是谁做的、那里的一小段代码
#[derive(Clone)]
pub struct Origin {
    pub draw: usize,
    pub first: u32,
    pub who: String,
    pub code: String,
}

/// hide 藏掉的：第几块网格、从 indices 第几个起、第几处
pub type PartKey = (usize, u32, usize);

pub struct Scene {
    pub file: Vec<u8>,
    pub textures: Vec<SceneTexture>,
    pub materials: Vec<Material>,
    pub draws: Vec<Draw>,
    pub verts: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// 第 0 个是「不动」
    pub instances: Vec<Instance>,
    /// 走不进去的
    pub solid: Vec<Rect>,
    /// 能走的
    pub walk: Vec<Rect>,
    pub bits: Vec<Bit>,
    /// 转轴在哪
    pub spin: V3,
    /// 水珠从哪喷出来：x、z
    pub spray: (f32, f32),
    /// 场景包附带的一个数，引擎不用，留给游戏
    pub extra: f32,

    /// 跑自检时才读，可以没有：场景包旁边、名字后面再加 .txt 的那个文件。引擎不管里面写的什么，原样给 pick 和 find 用
    pub origins: Vec<Origin>,
    /// 没读进来的原因
    pub origins_why: String,
    /// hide 藏掉的 → 藏之前占的方框
    pub hidden: BTreeMap<PartKey, (V3, V3)>,
    /// 改了 solid 都要让它加一，Nav 看它要不要重算
    pub walls: u32,

    // 算一次就留着，改了场景要调 changed()，在 parts.rs
    pub(crate) parts: OnceLock<Parts>,
    pub(crate) things: OnceLock<Things>,
    pub(crate) said: Vec<Said>,
    pub(crate) moved: Walls,
}

struct Reader<'a> {
    f: &'a [u8],
    n: usize,
}
impl<'a> Reader<'a> {
    fn range(&mut self, k: usize) -> Result<Range<usize>> {
        let to = self.n.checked_add(k).filter(|&to| to <= self.f.len()).ok_or("场景包不完整，请重新导出")?;
        let r = self.n..to;
        self.n = to.next_multiple_of(4);
        Ok(r)
    }
    fn one<T: Pod>(&mut self) -> Result<T> {
        let r = self.range(size_of::<T>())?;
        Ok(bytemuck::pod_read_unaligned(&self.f[r]))
    }
    fn i(&mut self) -> Result<i32> {
        self.one()
    }
    /// 有几个
    fn count(&mut self) -> Result<usize> {
        usize::try_from(self.i()?).map_err(|_| broken())
    }
    fn many<T: Pod>(&mut self, to: &mut Vec<T>, count: usize) -> Result<()> {
        let r = self.range(count.saturating_mul(size_of::<T>()))?;
        let at = to.len();
        to.resize(at + count, T::zeroed());
        bytemuck::cast_slice_mut(&mut to[at..]).copy_from_slice(&self.f[r]);
        Ok(())
    }
}
fn broken() -> String {
    "场景包里的数字对不上，请重新导出".into()
}

impl Scene {
    /// origins：要不要读旁边的来源文件，自检才用
    pub fn load(path: impl AsRef<Path>, origins: bool) -> Result<Scene> {
        let path = path.as_ref();
        let mut s = Scene::parse(read_file(path)?)?;
        if origins {
            let mut side = path.as_os_str().to_owned();
            side.push(".txt");
            match std::fs::read(&side) {
                Err(_) => s.origins_why = "场景包没有带来源".into(),
                Ok(text) => s.read_origins(&String::from_utf8_lossy(&text)),
            }
        }
        Ok(s)
    }

    pub fn parse(file: Vec<u8>) -> Result<Scene> {
        let mut r = Reader { f: &file, n: 0 };
        if r.one::<[u8; 4]>()? != *b"TOWN" || r.i()? != 1 {
            return Err("场景包的版本不对，请重新导出".into());
        }
        let mut textures = vec![];
        for _ in 0..r.count()? {
            let (w, h, repeat, nearest) = (r.i()? as u32, r.i()? as u32, r.i()? != 0, r.i()? != 0);
            let size = r.count()?;
            textures.push(SceneTexture { w, h, repeat, nearest, pixels: Pixels::Packed(r.range(size)?) });
        }
        let mut materials = vec![];
        for _ in 0..r.count()? {
            let [tex, lit, side, transparent, cut, anim] = r.one::<[i32; 6]>()?;
            let tex = usize::try_from(tex).ok();
            if tex.is_some_and(|t| t >= textures.len()) || !(0..3).contains(&side) {
                return Err(broken());
            }
            materials.push(Material {
                tex,
                lit: lit != 0,
                side: side as usize,
                transparent: transparent != 0,
                cut: cut != 0,
                anim,
                color: r.one()?,
                emissive: r.one()?,
                uv: r.one()?,
            });
        }
        let mut instances = vec![Instance::STILL];
        let (mut draws, mut verts, mut indices) = (vec![], vec![], vec![]);
        for _ in 0..r.count()? {
            let (mat, attach, flags) = (r.count()?, r.i()?, r.i()? as u32);
            let (nv, ni, inst) = (r.count()?, r.count()?, r.count()?);
            let attach = match attach {
                0 => Attach::Static,
                1 => Attach::Spin,
                6 => Attach::Drops,
                _ => return Err(broken()),
            };
            let (center, radius) = (r.one()?, r.one()?);
            let (vertex_offset, first_index) = (verts.len() as u32, indices.len());
            r.many(&mut verts, nv)?;
            r.many(&mut indices, ni)?;
            let (mut first_instance, mut instance_count) = (0, 1);
            if inst > 0 {
                (first_instance, instance_count) = (instances.len() as u32, inst as u32);
                r.many(&mut instances, inst)?;
            }
            // 坏了的文件不能指到别处去
            if mat >= materials.len() || ni % 3 != 0 || indices[first_index..].iter().any(|&i: &u32| i as usize >= nv) {
                return Err(broken());
            }
            draws.push(Draw {
                mat,
                attach,
                flags,
                first_index: first_index as u32,
                index_count: ni as u32,
                first_instance,
                instance_count,
                vertex_offset,
                center,
                radius,
            });
        }
        let (mut solid, mut walk, mut bits) = (vec![], vec![], vec![]);
        let n = r.count()?;
        r.many(&mut solid, n)?;
        let n = r.count()?;
        r.many(&mut walk, n)?;
        let spin = r.one()?;
        let spray = (r.one()?, r.one()?);
        let extra = r.one()?;
        let n = r.count()?;
        r.many(&mut bits, n)?;
        Ok(Scene { file, textures, materials, draws, verts, indices, instances, solid, walk, bits, spin, spray, extra, ..Scene::empty() })
    }

    /// 什么都没有的场景，游戏自己往里放东西。instances 第 0 个已经放好了「不动」
    pub fn empty() -> Scene {
        Scene {
            file: vec![],
            textures: vec![],
            materials: vec![],
            draws: vec![],
            verts: vec![],
            indices: vec![],
            instances: vec![Instance::STILL],
            solid: vec![],
            walk: vec![],
            bits: vec![],
            spin: V3::default(),
            spray: (0., 0.),
            extra: 0.,
            origins: vec![],
            origins_why: String::new(),
            hidden: BTreeMap::new(),
            walls: 0,
            parts: OnceLock::new(),
            things: OnceLock::new(),
            said: vec![],
            moved: Walls::default(),
        }
    }

    /// 第一行是场景包的 CRC32，对不上就是旧的，不用。后面一行一条：第几块网格、从第几个三角形起、谁做的、一小段代码（可以没有），用制表符隔开
    fn read_origins(&mut self, text: &str) {
        let mut lines = text.lines();
        if lines.next().and_then(|l| u32::from_str_radix(l.trim(), 16).ok()) != Some(crc32(0, &self.file)) {
            self.origins_why = "来源和场景包对不上，请重新导出".into();
            return;
        }
        for line in lines {
            let mut s = line.splitn(4, '\t');
            let (Some(Ok(draw)), Some(Ok(first)), Some(who)) = (s.next().map(str::parse::<usize>), s.next().map(str::parse::<u32>), s.next()) else {
                continue;
            };
            if !who.is_empty() && self.draws.get(draw).is_some_and(|d| first.saturating_mul(3) <= d.index_count) {
                self.origins.push(Origin { draw, first, who: who.into(), code: s.next().unwrap_or("").into() });
            }
        }
        self.origins.sort_by_key(|o| (o.draw, o.first));
    }

    /// origins 里的第几条，没有就回空的
    pub fn origin_of(&self, draw: usize, triangle: u32) -> Option<usize> {
        let i = self.origins.partition_point(|o| (o.draw, o.first) <= (draw, triangle)).checked_sub(1)?;
        (self.origins[i].draw == draw).then_some(i)
    }

    /// 第几张贴图解开以后的样子，从最下面一行开始存的
    pub fn picture(&self, i: usize) -> Option<Picture> {
        match &self.textures[i].pixels {
            Pixels::Packed(r) => Picture::decode(&self.file[r.clone()]),
            Pixels::Loaded(p) => Some(p.clone()),
        }
    }

    /// 这块网格里 indices 第 k 个那一角，还没摆到场景里的位置
    pub fn vertex(&self, d: &Draw, k: usize) -> &Vertex {
        &self.verts[(d.vertex_offset + self.indices[k]) as usize]
    }

    /// 从 from 朝 dir 看过去，第一个碰到的地面、墙或屋顶。材质标了「可切」的墙，高过 cut 的部分已经切掉，不算
    pub fn hit(&self, from: V3, dir: V3, cut: f32) -> Option<V3> {
        let mut best = 1e9f32;
        for d in &self.draws {
            let m = &self.materials[d.mat];
            let oc = d.center - from;
            let (along, r2) = (oc.dot(dir), d.radius * d.radius);
            // 一份网格摆很多处的小东西、花草卡片点得穿，直接落到后面的地上
            if d.attach != Attach::Static
                || d.first_instance != 0
                || d.flags & CARDS != 0
                || m.emissive.w > 0.
                || along < -d.radius
                || oc.dot(oc) - along * along > r2
            {
                continue;
            }
            for i in d.indices().step_by(3) {
                let p = [0, 1, 2].map(|k| V3::from(self.vertex(d, i + k).pos));
                let (a, b) = (p[1] - p[0], p[2] - p[0]);
                let h = dir.cross(b);
                let s = from - p[0];
                let q = s.cross(a);
                let det = a.dot(h);
                if det.abs() < 1e-9 {
                    continue;
                }
                let (u, v, t) = (s.dot(h) / det, dir.dot(q) / det, b.dot(q) / det);
                if u < 0. || v < 0. || u + v > 1. || t < 0.1 || t >= best || (m.cut && from.y + dir.y * t > cut) {
                    continue;
                }
                best = t;
            }
        }
        (best < 1e9).then(|| from + dir * best)
    }
}

/// 接着 before 往下算，从头算就写 0
pub fn crc32(before: u32, data: &[u8]) -> u32 {
    static TABLE: LazyLock<[u32; 256]> =
        LazyLock::new(|| std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 })));
    let table = &*TABLE;
    !data.iter().fold(!before, |c, &b| table[((c ^ u32::from(b)) & 255) as usize] ^ (c >> 8))
}
