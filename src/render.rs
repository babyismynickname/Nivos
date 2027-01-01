//! 画面：影子、场景、角色、后期。画什么由游戏每帧交来的 View 决定
use crate::edit::Before;
use crate::gpu::*;
use crate::util::{asset, fail, headless};
use crate::window::{self, Window};
use bytemuck::{Pod, Zeroable};
use nivos_core::app::{FOV, View};
use nivos_core::model::load_shape;
use nivos_core::picture::Picture;
use nivos_core::*;
use std::collections::BTreeMap;
use std::f32::consts::PI;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// 描边、遮蔽的粗细按「竖着 540 格」算，换分辨率看着一样粗
const LOWH: f32 = 540.;
const SHADOW: u32 = 4096;
const NEAR: f32 = 0.5;
const FAR: f32 = 200.;
const HDR: Format = Format::R16G16B16A16_FLOAT;
pub(crate) const SHOT: Format = Format::R8G8B8A8_UNORM;
pub(crate) const FLOATS: Format = Format::R32G32B32A32_FLOAT;
/// 喷出来的水珠有几颗；每帧另摆的里面，最后一个是落点
const DROPS: u32 = 90;
/// 什么都没画到的地方：画面上是什么颜色、查画面时记成什么
const SKY: u32 = 0xb8b2a2;
/// 倒影里没东西的地方是天
const MIRROR_SKY: [f32; 4] = [0.62, 0.74, 0.86, 1.];
/// 正对太阳的面拿到几成太阳光，和 scene.frag 里的 SUNK 一样
pub(crate) const SUN: f32 = 1.05;
pub(crate) const NOTHING: [f32; 4] = [-1., 0., 0., 0.];
/// 一圈。只取四位小数，不要改：截图要和底图一个点不差
#[allow(clippy::approx_constant)]
const ROUND: f64 = 6.2832;

/// 角色：模型、贴图（assets 里的文件名）、站起来多高、各部位的颜色
#[derive(Clone)]
pub struct Pet {
    pub model: String,
    pub texture: String,
    pub height: f32,
    pub body: u32,
    pub cheek: u32,
    pub cream: u32,
    pub blush: u32,
    pub dark: u32,
    pub foot: u32,
}

/// 光的颜色和强弱
#[derive(Clone, Copy)]
pub struct Lamp {
    pub color: u32,
    pub power: f32,
}
impl Lamp {
    pub(crate) fn light(&self) -> V4 {
        (hex(self.color) * self.power).v4(0.)
    }
}
/// 不改就是引擎自带的这一套；游戏可以在跑起来之前改，检查脚本里用 look 临时改
#[derive(Clone)]
pub struct Look {
    /// 太阳，只加在亮面上
    pub sun: Lamp,
    /// 朝上的面主要看它，影子里的颜色也是
    pub sky: Lamp,
    /// 朝侧、朝下的面掺得多
    pub ground: Lamp,
    /// 到处都加一点
    pub fill: Lamp,
    /// 太阳在哪边，从场景看过去。影子范围按 18 米左右的长度算
    pub from: V3,
    /// 光有多像真的：0 是二分阴影；1 是连续明暗、软影子、反弹光、反光、倒影；中间的数是两种掺着来
    pub real: f32,
    /// 下面四个只在 real 大于 0 时有用，1 是正常。影子多软
    pub soft: f32,
    /// 反弹光多强
    pub bounce: f32,
    /// 反光多亮
    pub shine: f32,
    /// 草叶多透光
    pub thru: f32,
}
impl Default for Look {
    fn default() -> Look {
        let lamp = |color, power| Lamp { color, power };
        Look {
            sun: lamp(0xffe6c8, 4.9),
            sky: lamp(0xcdd4e0, 1.8),
            ground: lamp(0x85847e, 1.8),
            fill: lamp(0xe2e2e8, 1.1),
            from: v3(-11., 13., -5.5),
            real: 0.,
            soft: 1.,
            bounce: 1.,
            shine: 1.,
            thru: 1.,
        }
    }
}
/// 一盏小灯。最多 5 盏
#[derive(Clone)]
pub struct Light {
    pub pos: V3,
    pub power: f32,
    pub reach: f32,
    pub color: u32,
    pub flicker: bool,
}

// ───── 和着色器里的 cbuffer 一一对应，全部用 4 个一组，免得对不齐 ─────
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct VFrame {
    view_proj: Mat,
    shadow: Mat,
    misc: V4,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct VObj {
    model: Mat,
    uv: V4,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FFrame {
    sun_dir: V4,
    sun: V4,
    fill_dir: V4,
    fill: V4,
    sky: V4,
    ground: V4,
    fire_pos: [V4; 5],
    fire: [V4; 5],
    misc: V4,
    eye: V4,
    gi_lo: V4,
    gi_dim: V4,
    knobs: V4,
    sun_r: V4,
    sun_u: V4,
    water: V4,
    mirror: Mat,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Post {
    size: V4,
    par: V4,
    sun: V4,
    eye: V4,
    cam_r: V4,
    cam_u: V4,
    cam_f: V4,
    sky: V4,
    knobs: V4,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PetFrame {
    view_proj: Mat,
    view: Mat,
    proj: Mat,
    misc: V4,
}

#[derive(Clone)]
pub(crate) struct Tex {
    pub t: Texture,
    pub s: Sampler,
    pub w: u32,
    pub h: u32,
    /// 换过的图，横着竖着各多铺几遍
    pub kx: f32,
    pub ky: f32,
    /// 解开的图，种草、算反弹光要查颜色时才有
    pub pic: Option<Arc<Picture>>,
}
#[derive(Clone, Copy)]
struct Mesh {
    first: u32,
    count: u32,
    offset: u32,
}
/// 三种「两面怎么画」各一条
type Sides = [Pipeline; 3];
/// 画场景和加雾用的
struct Surfaces {
    /// 照常、镂空、不受光
    scene: [Sides; 3],
    glass: [Pipeline; 2],
    comp: Pipeline,
}
struct Pipelines {
    /// 二分阴影
    flat: Surfaces,
    /// 像真的光，Look::real 大于 0 时用。分开编，不开的时候一点都不多算
    real: Surfaces,
    /// 只画深浅，镜头看到的。不镂空、镂空
    depth: [Sides; 2],
    shadow: [Sides; 2],
    pet: Pipeline,
    pet_line: Pipeline,
    bright: Pipeline,
    blur: Pipeline,
    shot: Pipeline,
    window: Option<Pipeline>,
    tools: Option<Tools>,
}
/// 只有自检才用的
struct Tools {
    what: Sides,
    what_line: Pipeline,
    scene: [Sides; 3],
    comp: Pipeline,
    fin: Pipeline,
}
struct Samplers {
    repeat: Sampler,
    clamp: Sampler,
    pixel: Sampler,
    nearest: Sampler,
    linear: Sampler,
    shadow: Sampler,
}
struct Meshes {
    verts: Buffer,
    indices: Buffer,
    instances: Buffer,
    /// 每帧另摆的：飘的小片、水珠、落点
    moving: Buffer,
    moving_up: Transfer,
    pet: Mesh,
    pet_size: f32,
    pet_low: f32,
    quad: Mesh,
    ring: Mesh,
    /// 按管线、贴图排好的绘制顺序
    order: Vec<usize>,
}
/// 跟着画面大小变的画布
pub(crate) struct Canvas {
    /// 画面大小
    pub w: u32,
    pub h: u32,
    /// 场景画布大小
    pub low_w: u32,
    pub low_h: u32,
    /// 场景画布里几个点算一格（540 格高）
    unit: f32,
    /// 泛光用的小画布
    half_w: u32,
    half_h: u32,
    pub rt: Texture,
    depth: Texture,
    pub ao: Texture,
    half1: Texture,
    half2: Texture,
    /// 水面的倒影，宽高各是画面的一半
    mirror: Texture,
    mirror_depth: Texture,
}
impl Canvas {
    fn new(dev: &Device, w: u32, h: u32) -> Canvas {
        let k = if h <= 1600 { 2 } else { 1 }; // 多画几倍再缩回来，边缘才平滑
        let (low_w, low_h) = (w * k, h * k);
        let unit = low_h as f32 / LOWH;
        let half = |n: u32| ((n as f32 / unit / 2.) as u32).max(1);
        let (half_w, half_h) = (half(low_w), half(low_h));
        let to = |w, h, f| dev.target(w, h, f);
        Canvas {
            w,
            h,
            low_w,
            low_h,
            unit,
            half_w,
            half_h,
            rt: dev.target_cleared(low_w, low_h, HDR, sky()),
            depth: to(low_w, low_h, DEPTH),
            ao: to(low_w, low_h, HDR),
            half1: to(half_w, half_h, HDR),
            half2: to(half_w, half_h, HDR),
            mirror: dev.target_cleared((w / 2).max(1), (h / 2).max(1), HDR, MIRROR_SKY),
            mirror_depth: to((w / 2).max(1), (h / 2).max(1), DEPTH),
        }
    }
}
/// 再画一遍、只记每一点是什么的画布：三张颜色、一张深度
pub(crate) struct Asked {
    pub color: [Texture; 3],
    pub depth: Texture,
}
/// 画到哪里去
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum To {
    Window,
    /// 截图用的画布
    Shot,
}
#[derive(Clone, Copy, Default)]
pub(crate) struct Stats {
    pub draws: u32,
    pub shadow_draws: u32,
    pub texture_mb: f32,
}

pub struct Renderer {
    pub look: Look,
    /// 脚本里的 hide、move、place 会临时改它
    pub scene: Scene,
    pub(crate) dev: Device,
    pub(crate) stats: Stats,
    pub(crate) canvas: Canvas,
    pub(crate) tex: Vec<Tex>,
    pub(crate) before: Option<Before>,
    /// 场景改过，下次画之前要重传
    pub(crate) stale: bool,
    /// hide、move 动的东西原来占的地方
    pub(crate) edited: Rect,
    /// why 用：只算到第几步，0 是照常画
    pub(crate) step: u32,
    pub(crate) pet: Pet,
    lights: Vec<Light>,
    white: Tex,
    pet_tex: Tex,
    pipes: Pipelines,
    samplers: Samplers,
    meshes: Meshes,
    shadow_map: Texture,
    pub(crate) light: Baked,
}
/// 提前算好的反弹光，在 bake.rs 里算
pub(crate) struct Baked {
    /// 红、绿、蓝各一张立体图
    pub maps: [Texture; 3],
    /// 三张图接在一起；没算过就是空的
    pub data: Vec<u16>,
    /// 从哪开始、几米一个点
    pub lo: V4,
    /// 三个方向各几个点，w 是 0 就是还没算
    pub dim: V4,
}

fn sky() -> [f32; 4] {
    let c = hex(SKY);
    [c.x, c.y, c.z, 1.]
}
fn shader(name: &str) -> &'static [u8] {
    const ALL: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/shaders.rs"));
    ALL.iter().find(|(n, _)| *n == name).map_or_else(|| fail(&format!("没有这个着色器：{name}")), |(_, code)| code)
}

fn build_pipelines(dev: &Device) -> Pipelines {
    use Cull::{Back, Front, None as Both};
    const CULL: [Cull; 3] = [Back, Front, Both];
    let scene = |vert: &str, frag: &str, (textures, uniforms): (u32, u32), cull: Cull, colors: (u32, Format), blend: bool| {
        dev.pipeline(&Spec {
            vert: shader(vert),
            frag: shader(frag),
            vert_uniforms: 2,
            frag_textures: textures,
            frag_uniforms: uniforms,
            cull,
            layout: if vert.starts_with("pet") { Layout::Pet } else { Layout::Scene },
            colors,
            blend,
        })
    };
    let post = |frag: &str, textures: u32, to: Format| {
        dev.pipeline(&Spec {
            vert: shader("post.vert"),
            frag: shader(frag),
            vert_uniforms: 0,
            frag_textures: textures,
            frag_uniforms: 1,
            cull: Both,
            layout: Layout::Screen,
            colors: (1, to),
            blend: false,
        })
    };
    let one = (1, HDR);
    let lit = |frag: &str| CULL.map(|c| scene("scene.vert", frag, (7, 2), c, one, false));
    let surfaces = |plain: &str, cut: &str, comp: &str| Surfaces {
        scene: [plain, cut, "scene.frag.UNLIT"].map(lit),
        glass: [Front, Back].map(|c| scene("scene.vert", plain, (7, 2), c, one, true)),
        comp: post(comp, 2, HDR),
    };
    // 影子图里画背面，少出斑纹
    let shadow = |frag: &str, uses: (u32, u32)| [Front, Back, Both].map(|c| scene("scene.vert.SHADOW", frag, uses, c, (0, Format::INVALID), false));
    let depth = |frag: &str, uses: (u32, u32)| CULL.map(|c| scene("scene.vert", frag, uses, c, (0, Format::INVALID), false));
    Pipelines {
        depth: [depth("shadow.frag", (0, 0)), depth("shadow.frag.CUT", (1, 1))],
        flat: surfaces("scene.frag", "scene.frag.CUT", "comp.frag"),
        real: surfaces("scene.frag.REAL", "scene.frag.CUT_REAL", "comp.frag.REAL"),
        shadow: [shadow("shadow.frag", (0, 0)), shadow("shadow.frag.CUT", (1, 1))],
        pet: scene("pet.vert", "pet.frag", (1, 1), Back, one, false),
        pet_line: scene("pet.vert.LINE", "pet.frag.LINE", (0, 0), Front, one, false),
        bright: post("bright.frag", 2, HDR),
        blur: post("blur.frag", 2, HDR),
        shot: post("fin.frag", 3, SHOT),
        window: dev.screen_format().map(|f| post("fin.frag", 3, f)),
        tools: headless().then(|| Tools {
            what: CULL.map(|c| scene("scene.vert.WHO", "pick.frag", (1, 1), c, (3, FLOATS), false)),
            what_line: scene("pet.vert.LINE", "pick.frag.PET", (0, 0), Front, (3, FLOATS), false),
            scene: ["scene.frag.WHY", "scene.frag.CUT_WHY", "scene.frag.UNLIT_WHY"].map(lit),
            comp: post("comp.frag.WHY", 2, HDR),
            fin: post("fin.frag.WHY", 3, SHOT),
        }),
    }
}

impl Renderer {
    /// win 可以是空的：只截图
    pub fn new(win: Option<&Window>, scene: Scene, pet: Pet, lights: Vec<Light>) -> Renderer {
        let dev = Device::new(win, window::hint("NIVOS_GPU_DEBUG"));
        let sampler = |smooth, mips, repeat, aniso, compare| dev.sampler(SamplerSpec { smooth, mips, repeat, aniso, compare });
        let samplers = Samplers {
            repeat: sampler(true, true, true, 8., false), // 场景贴图
            clamp: sampler(true, true, false, 8., false),
            pixel: sampler(true, false, false, 0., false), // 花草图集
            nearest: sampler(false, false, false, 0., false),
            linear: sampler(true, false, false, 0., false),
            shadow: sampler(true, false, false, 0., true),
        };
        let mut stats = Stats::default();
        let (tex, pet_tex, white) = load_textures(&dev, &samplers, &scene, &pet, &mut stats);
        let meshes = load_meshes(&dev, &scene, &pet);
        let mut cmd = dev.commands();
        let light = Baked { maps: [0; 3].map(|_| dev.volume(&mut cmd, [1; 3], &[0; 4])), data: vec![], lo: V4::default(), dim: V4::default() };
        cmd.submit();
        Renderer {
            look: Look::default(),
            canvas: Canvas::new(&dev, 16, 16),
            pipes: build_pipelines(&dev),
            shadow_map: dev.target(SHADOW, SHADOW, DEPTH),
            before: None,
            stale: false,
            edited: Rect::EMPTY,
            step: 0,
            scene,
            stats,
            tex,
            pet,
            lights,
            white,
            pet_tex,
            samplers,
            meshes,
            light,
            dev,
        }
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        if (w, h) != (self.canvas.w, self.canvas.h) {
            self.canvas = Canvas::new(&self.dev, w, h);
        }
    }

    /// 传一张贴图
    pub(crate) fn upload(&self, cmd: &mut Commands, img: &Picture, nearest: bool, repeat: bool) -> Tex {
        upload(&self.dev, &self.samplers, cmd, img, nearest, repeat)
    }

    /// 镜头的投影矩阵
    pub(crate) fn proj(&self) -> Mat {
        let c = &self.canvas;
        Mat::perspective(2. * ((FOV / 2.).tan() * c.low_h as f32 / c.unit / LOWH).atan(), c.low_w as f32 / c.low_h as f32, NEAR, FAR)
    }

    /// 每帧另摆的：飘的小片、水珠、落点
    fn place_moving(&self, g: &View, cmd: &mut Commands) {
        let (t, s) = (g.time, &self.scene);
        let mut all = Vec::with_capacity(s.bits.len() + DROPS as usize + 1);
        let mut put = |m: Mat, c: V3| {
            all.push(Instance { row: [0, 1, 2].map(|r| [0, 1, 2, 3].map(|k| m.at(r, k))), col: [c.x, c.y, c.z, 1.] });
        };
        for b in &s.bits {
            let gold = b.gold > 0.5;
            let y = (f64::from(b.y + 40.) - t * (if gold { -0.07 } else { 0.22 })) % 4.2;
            let wrap = |v: f32, c: f32| ((v - c + 8.) % 16. + 16.) % 16. - 8. + c;
            let k = f64::from(b.k);
            let at = v3(wrap(b.x, g.center.x) + (t * 0.6 + k).sin() as f32 * 0.5, y as f32 + 0.1, wrap(b.z, g.center.z));
            let size = if gold { v3(0.03, 0.03, 1.) } else { v3(0.07, 0.04, 1.) };
            put(Mat::compose(at, Quat::euler((t * 1.3 + k) as f32, b.k, (t + k) as f32), size), b.col);
        }
        let ones = v3(1., 1., 1.);
        for i in 0..DROPS {
            let n = f64::from(i);
            let (u, a) = ((t * 0.9 + n * 0.618) % 1., ((n * 12.9898).sin() * 43758.5) % 1. * ROUND);
            let r = u * (0.45 + f64::from(i % 7) * 0.035);
            let (x, z) = (f64::from(s.spray.0) + a.cos() * r, f64::from(s.spray.1) + a.sin() * r);
            put(Mat::compose(v3(x as f32, (1.2 + u * 1.5 - u * u * 2.25) as f32, z as f32), Quat::NONE, ones), ones);
        }
        // 落点：刚点下去大一圈，很快收小
        let (mut m, age) = g.mark.unwrap_or_default();
        m.y = 0.04;
        // 往镜头挪一点、同时缩一点：看着位置大小不变，又不会被石板的起伏埋住
        let d = (g.eye - m).length();
        let near = 1. - 0.4 / d;
        let size = (0.2 + 0.16 * (-age * 9.).exp()) * (d / 20.).max(1.) * near;
        put(Mat::compose(g.eye + (m - g.eye) * near, Quat::NONE, v3(size, 1., size)), hex(0xfff6e4));

        let mesh = &self.meshes;
        mesh.moving_up.write(true, |to| to.copy_from_slice(bytemuck::cast_slice(&all)));
        cmd.upload(&mesh.moving_up, &mesh.moving, true);
    }

    /// 贴图怎么铺：缩放和偏移，会动的跟着时间走
    fn uv(&self, m: &Material, t: f64) -> V4 {
        let mut u = m.uv;
        if let Some(x) = m.tex.map(|i| &self.tex[i]) {
            u = v4(u.x * x.kx, u.y * x.ky, u.z * x.kx, u.w * x.ky);
        }
        let beat = |speed: f64, around: f64| ((t * speed).floor() % around) as f32;
        let slow = ((t * 4.) % 512.) as f32;
        match m.anim {
            1 => (u.z, u.w) = (beat(5., 256.) / 256., beat(3., 256.) / 256.),
            2 => u.z = slow.floor() / 512.,
            3 => (u.z, u.w) = (slow.floor() / 512., beat(6., 512.) / 512.),
            _ => {}
        }
        u
    }

    /// ask：不空时再画一遍，记下每一点是什么
    pub(crate) fn frame(&mut self, g: &View, cmd: &mut Commands, out: &Texture, to: To, ask: Option<&Asked>) {
        if self.stale {
            self.meshes = load_meshes(&self.dev, &self.scene, &self.pet); // 场景临时改过，整个重传
            self.stale = false;
        }
        let this = &*self;
        let (scene, mesh, canvas) = (&this.scene, &this.meshes, &this.canvas);
        let t = g.time;
        // 镜头和太阳
        let view = Mat::look_at(g.eye, g.target);
        let proj = this.proj();
        let vp = proj * view;
        let so = this.look.from;
        let sf = so.normalize();
        let sr = v3(0., 1., 0.).cross(sf).normalize();
        let su = sf.cross(sr);
        // 影子范围跟着镜头走；按影子图的一格对齐，走路时影子边不抖
        let q = 1. + (g.wide * 8. + 0.5).floor() / 8.;
        let sun_vp = {
            let (a, b) = (34. * q / SHADOW as f32, 29. * q / SHADOW as f32);
            let r = (g.sun_at.dot(sr) / a + 0.5).floor() * a;
            let u = (g.sun_at.dot(su) / b + 0.5).floor() * b;
            let p = sr * r + su * u + sf * g.sun_at.dot(sf);
            Mat::ortho(-17. * q, 17. * q, -15. * q, 14. * q, -40., 60.) * Mat::look_at(p + so, p)
        };
        let mut half = Mat::ONE;
        for i in 0..2 {
            half.set(i, i, 0.5);
            half.set(i, 3, 0.5);
        }
        this.place_moving(g, cmd);

        let spin = Mat::compose(scene.spin, Quat::axis(v3(0., 0., 1.), ((-t * 0.55) % std::f64::consts::TAU) as f32), v3(1., 1., 1.));
        let model = |a: Attach| if a == Attach::Spin { spin } else { Mat::ONE };
        let pet_size = mesh.pet_size;
        let pet_at = Mat::compose(g.pet_pos, Quat::axis(v3(0., 1., 0.), g.pet_yaw), v3(1., 1., 1.))
            * Mat::compose(v3(0., -mesh.pet_low * pet_size, 0.), Quat::NONE, v3(pet_size, pet_size, pet_size));
        let plain = v4(1., 1., 0., 0.);
        let visible = |d: &Draw, f: &Frustum| match d.attach {
            Attach::Static => f.sees(d.center, d.radius),
            Attach::Spin => f.sees(scene.spin, 6.),
            Attach::Drops => true,
        };
        let draw = |p: &mut Pass, d: &Draw| p.indexed(d.index_count, d.instance_count, d.first_index, d.vertex_offset, d.first_instance);
        let draw_mesh = |p: &mut Pass, m: Mesh| p.indexed(m.count, 1, m.first, m.offset, 0);
        let mut stats = Stats { draws: 0, shadow_draws: 0, ..this.stats };

        // 只画深浅，不算颜色。回画了几样
        let depths = |p: &mut Pass, pipes: &[Sides; 2], frame: &VFrame, f: &Frustum, wanted: &dyn Fn(&Draw, &Material) -> bool| {
            p.vert(0, frame);
            p.mesh(&mesh.verts, &mesh.instances, &mesh.indices);
            let mut cur: Option<&Pipeline> = None;
            let mut cur_tex = None; // 哪张贴图、扣到什么程度
            let mut placed = false; // 位置是不是已经发过「不动」
            let mut n = 0;
            for d in mesh.order.iter().map(|&i| &scene.draws[i]) {
                let m = &scene.materials[d.mat];
                if d.attach == Attach::Drops || !wanted(d, m) || !visible(d, f) {
                    continue;
                }
                let test = m.emissive.w > 0.;
                let pipe = &pipes[usize::from(test)][m.side];
                if !cur.is_some_and(|c| Rc::ptr_eq(c, pipe)) {
                    p.pipeline(pipe);
                    (cur, cur_tex) = (Some(pipe), None);
                }
                if test && cur_tex != Some((m.tex, m.emissive.w)) {
                    let x = this.texture(m);
                    p.textures(&[(&x.t, &x.s)]);
                    p.frag(0, &v4(m.emissive.w, 0., 0., 0.));
                    cur_tex = Some((m.tex, m.emissive.w));
                }
                let still = d.attach == Attach::Static && !test;
                if !(still && placed) {
                    p.vert(1, &VObj { model: model(d.attach), uv: if test { this.uv(m, t) } else { plain } });
                    placed = still;
                }
                draw(p, d);
                n += 1;
            }
            n
        };

        // ── 影子图 ──
        {
            let p = &mut cmd.draw(&[], Some((&this.shadow_map, true)));
            let frame = VFrame { view_proj: sun_vp, shadow: Mat::ONE, misc: v4(t as f32, 0., 0., 0.) };
            stats.shadow_draws = depths(p, &this.pipes.shadow, &frame, &Frustum::new(&sun_vp), &|d, _| d.flags & CAST != 0);
            p.vert(1, &VObj { model: pet_at, uv: plain });
            p.pipeline(&this.pipes.shadow[0][0]);
            draw_mesh(p, mesh.pet);
        }

        // ── 场景 ──
        let soft_time = v4((t % 3600.) as f32, 0., 0., 0.);
        let vs = VFrame { view_proj: vp, shadow: half * sun_vp, misc: soft_time };
        let why = if this.step > 0 { this.pipes.tools.as_ref() } else { None };
        let surfaces = if this.look.real > 0. { &this.pipes.real } else { &this.pipes.flat };
        // 倒影：看得见水面时，把镜头按水面翻到下面去，先画一张小的，画水面时来查。几处水面高低不同，只管离镜头对准的地方最近的一处
        let f = Frustum::new(&vp);
        let mut water: Option<(f32, f32)> = None; // 多远、多高
        if this.look.real > 0. && why.is_none() {
            for d in scene.draws.iter().filter(|d| scene.materials[d.mat].anim != 0 && d.index_count > 0 && visible(d, &f)) {
                let far = ((d.center.x - g.target.x).hypot(d.center.z - g.target.z) - d.radius).max(0.);
                if water.is_none_or(|(best, _)| far < best) {
                    water = Some((far, scene.vertex(d, d.first_index as usize).pos[1]));
                }
            }
        }
        let water = water.map(|(_, y)| (y, mirrored(g, &proj, y)));
        let mut ff = this.lighting(g, sf);
        // 影子图横着、竖着各是哪个方向，每米占几成
        (ff.sun_r, ff.sun_u) = (sr.v4(1. / (34. * q)), su.v4(1. / (29. * q)));
        if let Some((y, mirror_vp)) = water {
            (ff.water, ff.mirror) = (v4(y, 1., 0., 0.), half * mirror_vp);
            let (to, depth) = (&canvas.mirror, &canvas.mirror_depth);
            let color = Color { texture: to, load: Load::Clear(MIRROR_SKY), cycle: true };
            let mut brush = Brush::new(this, cmd.draw(&[color], Some((depth, true))), g, &this.white.t);
            brush.p.vert(0, &VFrame { view_proj: mirror_vp, ..vs });
            brush.p.frag(0, &FFrame { misc: v4((canvas.h / 2) as f32, g.cut, 0., 0.), water: v4(y, 0., 0., 0.), ..ff });
            brush.mesh(&mesh.instances);
            let f = Frustum::new(&mirror_vp);
            for d in mesh.order.iter().map(|&i| &scene.draws[i]) {
                let m = &scene.materials[d.mat];
                if visible(d, &f) && !m.transparent && m.anim == 0 && d.attach != Attach::Drops && d.flags & BLADES == 0 {
                    brush.draw(d, &surfaces.scene[m.kind()][m.side], model(d.attach));
                }
            }
            stats.draws += brush.draws;
        }
        let pf = PetFrame { view_proj: vp, view, proj, misc: soft_time };
        let pet_obj = VObj { model: pet_at, uv: v4(0.007 / pet_size, 0., 0., 0.) }; // 第二组是描边的粗细
        // 像真的光算一个点很贵：先只画一遍深浅，被挡住的点就不用算了
        let early = this.look.real > 0. && why.is_none();
        if early {
            let p = &mut cmd.draw(&[], Some((&canvas.depth, true)));
            depths(p, &this.pipes.depth, &vs, &f, &|d, m| !m.transparent && !m.cut && m.color.w >= 1. && d.flags & BLADES == 0);
        }
        {
            let color = Color { texture: &canvas.rt, load: Load::Clear(sky()), cycle: true };
            let mut brush = Brush::new(this, cmd.draw(&[color], Some((&canvas.depth, !early))), g, &canvas.mirror);
            brush.p.vert(0, &vs);
            brush.p.frag(0, &ff);
            brush.mesh(&mesh.instances);
            let mut panes: Vec<&Draw> = vec![];
            let mut drops = None;
            for d in mesh.order.iter().map(|&i| &scene.draws[i]) {
                let m = &scene.materials[d.mat];
                if !visible(d, &f) {
                    continue;
                }
                match (d.attach == Attach::Drops, m.transparent) {
                    (true, _) | (_, true) if why.is_some() => {} // 挡在前面的不算，要看的是后面那一面
                    (true, _) => drops = Some(d),
                    (_, true) => panes.push(d),
                    _ => {
                        brush.draw(d, &why.map_or(&surfaces.scene, |w| &w.scene)[m.kind()][m.side], model(d.attach));
                    }
                }
            }
            // 角色
            {
                let (p, c) = (&mut brush.p, &this.pet);
                p.vert(0, &pf);
                p.vert(1, &pet_obj);
                p.pipeline(&this.pipes.pet);
                p.textures(&[(&this.pet_tex.t, &this.pet_tex.s)]);
                let colors: [V4; 7] = [hex(c.body), hex(c.cheek), hex(c.cream), hex(c.blush), hex(c.dark), hex(c.foot), g.eye].map(|c| c.v4(0.));
                p.frag(0, &colors);
                draw_mesh(p, mesh.pet);
                p.pipeline(&this.pipes.pet_line);
                draw_mesh(p, mesh.pet);
                p.vert(0, &vs);
                p.frag(0, &ff);
            }
            // 水珠和飘的小片
            let bits = scene.bits.len() as u32;
            brush.mesh(&mesh.moving);
            if let Some(d) = drops.filter(|d| d.index_count > 0) {
                brush.draw(&Draw { first_instance: bits, instance_count: DROPS, ..*d }, &surfaces.scene[2][0], Mat::ONE);
            }
            if why.is_none() {
                brush.textures(&this.white);
                let p = &mut brush.p;
                p.pipeline(&surfaces.scene[2][2]);
                p.frag(1, &[v4(1., 1., 1., 1.), V4::default(), V4::default(), V4::default()]);
                p.vert(1, &VObj { model: Mat::ONE, uv: plain });
                p.indexed(mesh.quad.count, bits, mesh.quad.first, mesh.quad.offset, 0);
                if g.mark.is_some() {
                    p.indexed(mesh.ring.count, 1, mesh.ring.first, mesh.ring.offset, bits + DROPS);
                }
            }
            // 玻璃最后画，从远到近，先画背面再画正面
            if !panes.is_empty() {
                panes.sort_by(|a, b| (b.center - g.eye).length().total_cmp(&(a.center - g.eye).length()));
                brush.mesh(&mesh.instances);
                for d in panes {
                    for p in &surfaces.glass {
                        brush.draw(d, p, Mat::ONE);
                    }
                }
            }
            stats.draws += brush.draws;
        }

        // 同样的东西再画一遍，不算光，只记每一点是什么。飘的小片、水珠、落点不记；玻璃也不记，查到的是它后面的东西
        if let (Some(ask), Some(tools)) = (ask, &this.pipes.tools) {
            let colors = [0, 1, 2].map(|k| Color { texture: &ask.color[k], load: Load::Clear(NOTHING), cycle: false });
            let p = &mut cmd.draw(&colors, Some((&ask.depth, true)));
            p.mesh(&mesh.verts, &mesh.instances, &mesh.indices);
            let put = |p: &mut Pass, id: f32, x: &Tex, m: Option<&Material>, o: VObj| {
                p.pipeline(&tools.what[m.map_or(0, |m| m.side)]);
                p.textures(&[(&x.t, &x.s)]);
                let (color, test) = m.map_or((v4(1., 1., 1., 1.), 0.), |m| (m.color, m.emissive.w));
                p.frag(0, &[color, v4(id, test, if m.is_some_and(|m| m.cut) { g.cut } else { 1e9 }, 0.)]);
                p.vert(1, &o);
            };
            for &i in &mesh.order {
                let d = &scene.draws[i];
                let m = &scene.materials[d.mat];
                if d.attach == Attach::Drops || m.transparent || !visible(d, &f) {
                    continue;
                }
                put(p, i as f32, this.texture(m), Some(m), VObj { model: model(d.attach), uv: this.uv(m, t) });
                draw(p, d);
            }
            put(p, -2., &this.white, None, VObj { model: pet_at, uv: plain });
            draw_mesh(p, mesh.pet);
            // 描边也算角色
            p.vert(0, &pf);
            p.vert(1, &pet_obj);
            p.pipeline(&tools.what_line);
            draw_mesh(p, mesh.pet);
        }

        // ── 后期 ──
        let c = canvas;
        let ahead = (g.target - g.eye).normalize();
        let right = ahead.cross(v3(0., 1., 0.)).normalize();
        let u = Post {
            size: v4(c.low_w as f32, c.low_h as f32, c.w as f32, c.h as f32),
            par: v4(g.wide, g.focus, c.unit, this.step as f32),
            sun: v4(0.30, 0.97, 0., 0.),
            eye: ff.eye,
            cam_r: right.v4(1. / proj.at(0, 0)),
            cam_u: right.cross(ahead).v4(1. / proj.at(1, 1)),
            cam_f: ahead.v4(soft_time.x),
            sky: ff.sky,
            knobs: ff.knobs,
        };
        let (nearest, linear) = (&this.samplers.nearest, &this.samplers.linear);
        let mut post = |pipe: &Pipeline, to: &Texture, from: &Texture, s: &Sampler, glow: Option<&Texture>, u: &Post| {
            let mut p = cmd.draw(&[Color { texture: to, load: Load::Whatever, cycle: false }], None);
            p.pipeline(pipe);
            let mut all = vec![(from, s), (&c.depth, nearest)];
            all.extend(glow.map(|g| (g, linear)));
            p.textures(&all);
            p.frag(0, u);
            p.triangles(3);
        };
        post(why.map_or(&surfaces.comp, |w| &w.comp), &c.ao, &c.rt, nearest, None, &u);
        post(&this.pipes.bright, &c.half1, &c.ao, nearest, None, &u);
        for r in [1.2, 3.4] {
            post(&this.pipes.blur, &c.half2, &c.half1, linear, None, &Post { par: v4(r / c.half_w as f32, 0., 0., 0.), ..u });
            post(&this.pipes.blur, &c.half1, &c.half2, linear, None, &Post { par: v4(0., r / c.half_h as f32, 0., 0.), ..u });
        }
        let last = match (why, to, &this.pipes.window) {
            (Some(w), ..) => &w.fin,
            (_, To::Window, Some(p)) => p,
            _ => &this.pipes.shot,
        };
        post(last, out, &c.ao, linear, Some(&c.half1), &u);
        self.stats = stats;
    }

    fn lighting(&self, g: &View, sun: V3) -> FFrame {
        let t = g.time;
        let mut ff = FFrame::zeroed();
        (ff.sun_dir, ff.sun) = (sun.v4(0.), self.look.sun.light());
        (ff.fill_dir, ff.fill) = (v3(-3., 5., 9.).normalize().v4((t % 3600.) as f32), self.look.fill.light()); // w 是时间，水面的波纹用
        (ff.sky, ff.ground) = (self.look.sky.light(), self.look.ground.light());
        for (i, f) in self.lights.iter().take(5).enumerate() {
            let k = if f.flicker { (1. + (t * 13.).sin() * 0.12 + (t * 7.3).sin() * 0.1) as f32 } else { 1. };
            ff.fire_pos[i] = f.pos.v4(f.reach);
            ff.fire[i] = (hex(f.color) * (f.power * k)).v4(0.);
        }
        ff.misc = v4(self.canvas.low_h as f32, g.cut, self.step as f32, 0.);
        let l = &self.look;
        ff.eye = g.eye.v4(l.real);
        (ff.gi_lo, ff.gi_dim) = (self.light.lo, self.light.dim);
        ff.knobs = v4(l.bounce, l.soft, l.shine, l.thru);
        ff
    }
    fn texture(&self, m: &Material) -> &Tex {
        m.tex.map_or(&self.white, |i| &self.tex[i])
    }

    /// 截图。path 存 png；raw 不空时，把后期之前、之后的场景画布也存下来，查问题用
    pub(crate) fn shot(&mut self, g: &View, path: &str, raw: Option<&str>) {
        let (w, h, low_w, low_h) = (self.canvas.w, self.canvas.h, self.canvas.low_w, self.canvas.low_h);
        let pic = self.dev.target(w, h, SHOT);
        let mut cmd = self.dev.commands();
        self.frame(g, &mut cmd, &pic, To::Shot, None);
        let back = cmd.download(&pic, Region { x: 0, y: 0, w, h }, 4);
        let low = Region { x: 0, y: 0, w: low_w, h: low_h };
        let more: Vec<_> = raw
            .map(|raw| [(&self.canvas.rt, ".raw.f16"), (&self.canvas.ao, ".ao.f16")].map(|(t, tail)| (cmd.download(t, low, 8), format!("{raw}{tail}"))))
            .into_iter()
            .flatten()
            .collect();
        cmd.submit_wait();
        if !Picture::from_raw(w, h, back.read(<[u8]>::to_vec)).is_some_and(|p| p.save(path)) {
            fail(&format!("截图存不了：{path}"));
        }
        for (b, path) in more {
            if b.read(|b| std::fs::write(&path, b)).is_err() {
                fail(&format!("存不了：{path}"));
            }
        }
    }
}

/// 画场景的那一趟，记着上一次用的是什么，一样的就不重发
struct Brush<'a> {
    r: &'a Renderer,
    p: Pass<'a>,
    t: f64,
    eye: V3,
    /// 水面查的倒影；正在画倒影时不能查自己，给一张白的
    mirror: &'a Texture,
    cur: Option<&'a Pipeline>,
    cur_tex: Option<*const Tex>,
    /// 哪种材质、受不受影子、是不是花草；会动的、换过网格的要重发，就是空的
    cur_mat: Option<(usize, u32)>,
    draws: u32,
}
impl<'a> Brush<'a> {
    fn new(r: &'a Renderer, p: Pass<'a>, g: &View, mirror: &'a Texture) -> Brush<'a> {
        Brush { r, p, t: g.time, eye: g.eye, mirror, cur: None, cur_tex: None, cur_mat: None, draws: 0 }
    }
    /// scene.frag 要的七张，少绑一张都不行
    fn textures(&mut self, x: &Tex) {
        let (r, s) = (self.r, &self.r.samplers);
        let [a, b, c] = &r.light.maps;
        let all =
            [(&x.t, &x.s), (&r.shadow_map, &s.shadow), (&r.shadow_map, &s.nearest), (a, &s.linear), (b, &s.linear), (c, &s.linear), (self.mirror, &s.linear)];
        self.p.textures(&all);
    }
    fn mesh(&mut self, instances: &Buffer) {
        self.p.mesh(&self.r.meshes.verts, instances, &self.r.meshes.indices);
        (self.cur, self.cur_mat) = (None, None);
    }
    fn draw(&mut self, d: &Draw, pipe: &'a Pipeline, at: Mat) {
        let m = &self.r.scene.materials[d.mat];
        let x = self.r.texture(m);
        if !self.cur.is_some_and(|c| Rc::ptr_eq(c, pipe)) {
            self.p.pipeline(pipe);
            (self.cur, self.cur_tex) = (Some(pipe), None);
        }
        if self.cur_tex != Some(x as *const _) {
            self.textures(x);
            self.cur_tex = Some(x);
        }
        let key = (d.mat, d.flags & (RECEIVE | CARDS));
        if self.cur_mat != Some(key) || d.attach != Attach::Static {
            let on = |b: bool| if b { 1. } else { 0. };
            let flags = v4(on(d.flags & RECEIVE != 0), on(d.flags & CARDS != 0), on(m.side == 2), on(m.cut));
            self.p.frag(1, &[m.color, m.emissive, flags, v4(on(m.anim != 0), 0., 0., 0.)]);
            self.p.vert(1, &VObj { model: at, uv: self.r.uv(m, self.t) });
            self.cur_mat = (d.attach == Attach::Static).then_some(key);
        }
        let mut many = d.instance_count;
        if d.flags & BLADES != 0 {
            many = (many as f32 * (26. / (d.center - self.eye).length()).clamp(0.3, 1.)) as u32; // 远处的草少画一些，丛的顺序本来就是打乱的
        }
        self.p.indexed(d.index_count, many, d.first_index, d.vertex_offset, d.first_instance);
        self.draws += 1;
    }
}

/// 按 y 这么高的水面翻到下面去的镜头。近处那一刀切在水面上：水面以下的东西不进倒影
fn mirrored(g: &View, proj: &Mat, y: f32) -> Mat {
    let flip = |p: V3| v3(p.x, 2. * y - p.y, p.z);
    let (eye, view) = (flip(g.eye), Mat::look_at(flip(g.eye), flip(g.target)));
    let n = v3(view.at(0, 1), view.at(1, 1), view.at(2, 1));
    let on = view.point(v3(eye.x, y + 0.01, eye.z));
    let cut = n.v4(-n.dot(on)); // 镜头坐标里的水面，朝上的一边留着
    let sign = |v: f32| if v == 0. { 0. } else { v.signum() };
    let q = v4(sign(cut.x) / proj.at(0, 0), sign(cut.y) / proj.at(1, 1), -1., (1. + proj.at(2, 2)) / proj.at(2, 3));
    let k = 1. / (cut.x * q.x + cut.y * q.y + cut.z * q.z + cut.w * q.w);
    let mut p = *proj;
    for (i, v) in [cut.x, cut.y, cut.z, cut.w].into_iter().enumerate() {
        p.set(2, i, v * k);
    }
    p * view
}

/// 镜头看得见的范围，六个面
struct Frustum([V4; 6]);
impl Frustum {
    fn new(m: &Mat) -> Frustum {
        let r = [0, 1, 2, 3].map(|i| v4(m.at(i, 0), m.at(i, 1), m.at(i, 2), m.at(i, 3)));
        let mix = |a: V4, s: f32, b: V4| {
            let q = v4(a.x + s * b.x, a.y + s * b.y, a.z + s * b.z, a.w + s * b.w);
            let l = (q.x * q.x + q.y * q.y + q.z * q.z).sqrt();
            v4(q.x / l, q.y / l, q.z / l, q.w / l)
        };
        Frustum([mix(r[3], 1., r[0]), mix(r[3], -1., r[0]), mix(r[3], 1., r[1]), mix(r[3], -1., r[1]), mix(r[2], 0., r[0]), mix(r[3], -1., r[2])])
    }
    fn sees(&self, c: V3, r: f32) -> bool {
        self.0.iter().all(|q| q.x * c.x + q.y * c.y + q.z * c.z + q.w >= -r)
    }
}

fn upload(dev: &Device, s: &Samplers, cmd: &mut Commands, img: &Picture, nearest: bool, repeat: bool) -> Tex {
    let sampler = if nearest {
        &s.pixel
    } else if repeat {
        &s.repeat
    } else {
        &s.clamp
    };
    Tex { t: dev.image(cmd, img.w(), img.h(), img.px(), !nearest), s: sampler.clone(), w: img.w(), h: img.h(), kx: 1., ky: 1., pic: None }
}

/// 几个线程一起解码，再传给显卡。回：场景的、角色的、一张纯白的
fn load_textures(dev: &Device, samplers: &Samplers, scene: &Scene, pet: &Pet, stats: &mut Stats) -> (Vec<Tex>, Tex, Tex) {
    let pet_file = asset(&pet.texture);
    let n = scene.textures.len();
    let done: Mutex<Vec<Option<Picture>>> = Mutex::new(vec![None; n + 1]);
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(12);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i > n {
                        break;
                    }
                    let p = if i < n { scene.picture(i) } else { Picture::load(&pet_file) };
                    done.lock().unwrap_or_else(PoisonError::into_inner)[i] = p;
                }
            });
        }
    });
    let mut cmd = dev.commands();
    let (mut batch, mut bytes) = (0, 0.);
    let mut all = vec![];
    for (i, p) in done.into_inner().unwrap_or_else(PoisonError::into_inner).into_iter().enumerate() {
        let Some(p) = p else { fail(if i < n { "场景包里有贴图解不开，请重新导出" } else { "角色的贴图解不开" }) };
        let (nearest, repeat) = scene.textures.get(i).map_or((false, true), |t| (t.nearest, t.repeat));
        all.push(upload(dev, samplers, &mut cmd, &p, nearest, repeat));
        let size = p.px().len();
        bytes += if nearest || size == 4 { size } else { size * 4 / 3 } as f64;
        batch += size;
        if batch > 64 << 20 {
            batch = 0;
            std::mem::replace(&mut cmd, dev.commands()).submit();
        }
    }
    let white = upload(dev, samplers, &mut cmd, &Picture::new(1, 1, [255; 4]), false, true);
    stats.texture_mb = ((bytes + 4.) / 1048576.) as f32;
    let pet = all.pop().unwrap_or_else(|| white.clone());
    (all, pet, white)
}

/// 颜色不变的一个点
fn dot(pos: V3, nrm: [i16; 4], uv: [f32; 2]) -> Vertex {
    Vertex { pos: [pos.x, pos.y, pos.z], nrm, uv, col: [0x3c00, 0x3c00, 0x3c00, 0] }
}
fn load_meshes(dev: &Device, scene: &Scene, pet: &Pet) -> Meshes {
    let (mut v, mut ix) = (scene.verts.clone(), scene.indices.clone());
    let mut add = |verts: Vec<Vertex>, indices: Vec<u32>| {
        let m = Mesh { first: ix.len() as u32, count: indices.len() as u32, offset: v.len() as u32 };
        v.extend(verts);
        ix.extend(indices);
        m
    };
    // 飘的小片用的 1×1 小方片
    let corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)];
    let quad = add(corners.map(|(x, y)| dot(v3(x, y, 0.), [0, 0, 32767, 0], [0.; 2])).to_vec(), vec![0, 1, 2, 0, 2, 3]);
    // 落点：贴着地的一圈，外沿半径 1
    const N: u32 = 40;
    let round = |k: u32| {
        let (a, r) = ((k / 2 * 2) as f32 * PI / N as f32, if k % 2 == 1 { 1. } else { 0.72 });
        dot(v3(a.cos() * r, 0., a.sin() * r), [0, 32767, 0, 0], [0.; 2])
    };
    let ring = add((0..N * 2).map(round).collect(), (0..N).flat_map(|k| [0, 1, 2, 2, 1, 3].map(|c| (k * 2 + c) % (N * 2))).collect());
    let (pet_verts, pet_indices, pet_size, pet_low) = load_pet(pet);
    let pet = add(pet_verts, pet_indices);

    let mut order: Vec<usize> = (0..scene.draws.len()).collect();
    order.sort_by_key(|&i| {
        let mat = scene.draws[i].mat;
        let m = &scene.materials[mat];
        (m.lit, m.side, m.emissive.w > 0. || m.cut, m.tex, mat)
    });
    let mut cmd = dev.commands();
    let size = (scene.bits.len() + DROPS as usize + 1) * size_of::<Instance>();
    Meshes {
        verts: dev.filled(&mut cmd, &v, false),
        indices: dev.filled(&mut cmd, &ix, true),
        instances: dev.filled(&mut cmd, &scene.instances, false),
        moving: dev.vertices(size),
        moving_up: dev.transfer(size, true),
        pet,
        pet_size,
        pet_low,
        quad,
        ring,
        order,
    }
}

/// 角色的模型。回：顶点、三角形、要放大几倍、脚底多高
fn load_pet(pet: &Pet) -> (Vec<Vertex>, Vec<u32>, f32, f32) {
    let s = load_shape(&asset(&pet.model)).unwrap_or_else(|why| fail(&why));
    // 同一个位置的点共用平均法线，描边才不会裂开
    let key = |p: V3| [p.x, p.y, p.z].map(|v| (v * 4e3).round() as i32);
    let mut sum: BTreeMap<[i32; 3], V3> = BTreeMap::new();
    for (&p, &n) in s.pos.iter().zip(&s.nrm) {
        let a = sum.entry(key(p)).or_default();
        *a = *a + n;
    }
    let point = |(&p, &uv): (&V3, &[f32; 2])| {
        let n = sum[&key(p)].normalize() * 32767.;
        dot(p, [snorm(n.x), snorm(n.y), snorm(n.z), 0], uv)
    };
    let verts = s.pos.iter().zip(&s.uv).map(point).collect();
    let (low, high) = s.pos.iter().fold((1e9f32, -1e9f32), |(l, h), p| (l.min(p.y), h.max(p.y)));
    (verts, s.indices, pet.height / (high - low), low)
}
