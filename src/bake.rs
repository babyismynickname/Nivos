//! 提前算好的反弹光：一片地方里每隔几十厘米放一个点，算出那里从四面八方来多少光（天空、别的东西弹过来的太阳光、亮着的窗），
//! 存成三张立体图给着色器查。太阳直接照到的不在里面，那个每帧用影子图算
use crate::render::{Lamp, Renderer, SUN};
use crate::util::{Short, fail};
use bytemuck::{Pod, Zeroable};
use nivos_core::picture::Picture;
use nivos_core::*;
use std::f32::consts::PI;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// 存成文件时开头的记号
const MARK: u32 = 0x3154474c;
/// 每个点的光在三张图里一共几个数
const EACH: usize = 12;

/// 每次都一样的随机数
pub(crate) struct Rng(pub u32);
impl Rng {
    /// 0 到 1
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16777216.
    }
    pub fn within(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

/// 图上的一点，u、v 出了 0 到 1 就接着铺
pub(crate) fn texel(p: &Picture, u: f32, v: f32) -> [u8; 4] {
    let wrap = |a: f32, n: u32| (((a - a.floor()) * n as f32) as u32).min(n - 1);
    p.at(wrap(u, p.w()), wrap(v, p.h()))
}

#[derive(Clone, Copy)]
struct Tri {
    a: V3,
    e: V3,
    f: V3,
    n: V3,
    draw: usize,
    /// 从 indices 第几个起
    at: usize,
    copy: usize,
}
impl Tri {
    fn bounds(&self) -> (V3, V3) {
        let (b, c) = (self.a + self.e, self.a + self.f);
        (self.a.min(b.min(c)), self.a.max(b.max(c)))
    }
    fn mid(&self) -> V3 {
        self.a + (self.e + self.f) * (1. / 3.)
    }
}
/// count 是 0 就是分叉：两个孩子在 left、left + 1；不然是从 left 起的几个三角形
struct Node {
    lo: V3,
    hi: V3,
    left: usize,
    count: usize,
}
struct Hit {
    t: f32,
    tri: usize,
    u: f32,
    v: f32,
}

fn axis(v: V3, k: usize) -> f32 {
    [v.x, v.y, v.z][k]
}
fn times(a: V3, b: V3) -> V3 {
    v3(a.x * b.x, a.y * b.y, a.z * b.z)
}
fn below(v: V3, most: f32) -> V3 {
    v.min(v3(most, most, most))
}
/// 垂直于 n 的两个方向
fn across(n: V3) -> (V3, V3) {
    let x = if n.y.abs() < 0.9 { v3(0., 1., 0.) } else { v3(1., 0., 0.) }.cross(n).normalize();
    (x, n.cross(x))
}
/// 合乎 good 的换到前面，回有几个
fn split_by<T>(all: &mut [T], good: impl Fn(&T) -> bool) -> usize {
    let mut n = 0;
    for i in 0..all.len() {
        if good(&all[i]) {
            all.swap(n, i);
            n += 1;
        }
    }
    n
}

struct World<'a> {
    s: &'a Scene,
    pics: Vec<Option<Arc<Picture>>>,
    tris: Vec<Tri>,
    nodes: Vec<Node>,
    /// 一个字节的颜色 → 线性
    linear: [f32; 256],
    sun_dir: V3,
    sun: V3,
    sky: V3,
    ground: V3,
}
impl World<'_> {
    fn build(&mut self) {
        self.nodes.push(Node { lo: EMPTY.0, hi: EMPTY.1, left: 0, count: self.tris.len() });
        self.split(0, 0);
    }
    fn split(&mut self, k: usize, depth: u32) {
        let (from, n) = (self.nodes[k].left, self.nodes[k].count);
        let tris = &mut self.tris[from..from + n];
        let (mut lo, mut hi) = EMPTY;
        let (mut mid_lo, mut mid_hi) = EMPTY;
        for t in &*tris {
            let ((a, b), m) = (t.bounds(), t.mid());
            (lo, hi) = (lo.min(a), hi.max(b));
            (mid_lo, mid_hi) = (mid_lo.min(m), mid_hi.max(m));
        }
        (self.nodes[k].lo, self.nodes[k].hi) = (lo, hi);
        if n <= 4 || depth > 48 {
            return;
        }
        // 三个方向各切 16 份，挑两边「大小乘个数」加起来最小的一刀，查起来最快
        const B: usize = 16;
        let d = mid_hi - mid_lo;
        let slot = |t: &Tri, x: usize| (((axis(t.mid(), x) - axis(mid_lo, x)) / axis(d, x) * B as f32) as usize).min(B - 1);
        let area = |(a, b): (V3, V3)| {
            let q = b - a;
            q.x * q.y + q.y * q.z + q.z * q.x
        };
        let join = |(a, b): (V3, V3), (c, d): (V3, V3)| (a.min(c), b.max(d));
        let mut best: Option<(f32, usize, usize)> = None; // 多大、哪个方向、切在第几份后面
        for x in (0..3).filter(|&x| axis(d, x) >= 1e-6) {
            let mut b = [(EMPTY, 0usize); B];
            for t in &*tris {
                let q = &mut b[slot(t, x)];
                *q = (join(q.0, t.bounds()), q.1 + 1);
            }
            let mut right = [0.; B];
            let mut sum = (EMPTY, 0);
            for i in (1..B).rev() {
                sum = (join(sum.0, b[i].0), sum.1 + b[i].1);
                right[i] = if sum.1 > 0 { area(sum.0) * sum.1 as f32 } else { 0. };
            }
            sum = (EMPTY, 0);
            for i in 0..B - 1 {
                sum = (join(sum.0, b[i].0), sum.1 + b[i].1);
                if sum.1 == 0 || sum.1 == n {
                    continue;
                }
                let s = area(sum.0) * sum.1 as f32 + right[i + 1];
                if best.is_none_or(|b| s < b.0) {
                    best = Some((s, x, i));
                }
            }
        }
        let half = best.map_or(n / 2, |(_, x, cut)| split_by(tris, |t| slot(t, x) <= cut));
        let l = self.nodes.len();
        for (left, count) in [(from, half), (from + half, n - half)] {
            self.nodes.push(Node { lo, hi, left, count });
        }
        (self.nodes[k].left, self.nodes[k].count) = (l, 0);
        self.split(l, depth + 1);
        self.split(l + 1, depth + 1);
    }

    fn material(&self, t: &Tri) -> &Material {
        &self.s.materials[self.s.draws[t.draw].mat]
    }
    fn color_at(&self, t: &Tri, u: f32, v: f32) -> V4 {
        let (d, m) = (&self.s.draws[t.draw], self.material(t));
        let (mut q, mut c) = ([0.; 2], [0.; 3]);
        for (k, w) in [1. - u - v, u, v].into_iter().enumerate() {
            let p = self.s.vertex(d, t.at + k);
            (0..2).for_each(|i| q[i] += p.uv[i] * w);
            (0..3).for_each(|i| c[i] += from_half(p.col[i]) * w);
        }
        let i = self.s.instances[t.copy].col;
        let mut out = v4(m.color.x * c[0] * i[0], m.color.y * c[1] * i[1], m.color.z * c[2] * i[2], m.color.w);
        if let Some(p) = m.tex.and_then(|t| self.pics[t].as_ref()) {
            let [r, g, b, a] = texel(p, q[0] * m.uv.x + m.uv.z, q[1] * m.uv.y + m.uv.w);
            let at = |c: u8| self.linear[usize::from(c)];
            out = v4(out.x * at(r), out.y * at(g), out.z * at(b), out.w * f32::from(a) / 255.);
        }
        out
    }

    /// 从 o 朝 d 第一个碰到的。any：碰到一个就算，不用是最近的
    fn trace(&self, o: V3, d: V3, any: bool) -> Option<Hit> {
        let mut h: Option<Hit> = None;
        let mut far = 1e9f32;
        let inv = |v: f32| 1. / if v.abs() < 1e-8 { 1e-8 } else { v };
        let inv = v3(inv(d.x), inv(d.y), inv(d.z));
        // 进这个框之前走多远，碰不到是空的
        let enter = |n: &Node, far: f32| {
            let (a, b) = (times(n.lo - o, inv), times(n.hi - o, inv));
            let (l, r) = (a.min(b), a.max(b));
            let (t0, t1) = (l.x.max(l.y).max(l.z).max(0.), r.x.min(r.y).min(r.z).min(far));
            (t0 <= t1).then_some(t0)
        };
        let mut stack = [0; 128]; // 树最多分 50 层，每层最多多留一个
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let n = &self.nodes[stack[top]];
            if enter(n, far).is_none() {
                continue;
            }
            if n.count == 0 {
                let (a, b) = (n.left, n.left + 1);
                let (near, other) = match (enter(&self.nodes[a], far), enter(&self.nodes[b], far)) {
                    (Some(x), Some(y)) if x <= y => (Some(a), Some(b)),
                    (Some(_), Some(_)) => (Some(b), Some(a)),
                    (x, y) => (x.map(|_| a).or(y.map(|_| b)), None),
                };
                for k in [other, near].into_iter().flatten() {
                    stack[top] = k; // 近的后放，先查
                    top += 1;
                }
                continue;
            }
            for (i, t) in self.tris[n.left..n.left + n.count].iter().enumerate() {
                let p = d.cross(t.f);
                let det = t.e.dot(p);
                if det.abs() < 1e-12 {
                    continue;
                }
                let q = o - t.a;
                let r = q.cross(t.e);
                let (u, v, k) = (q.dot(p) / det, d.dot(r) / det, t.f.dot(r) / det);
                if u < 0. || v < 0. || u + v > 1. || k < 1e-4 || k >= far {
                    continue;
                }
                let hole = self.material(t).emissive.w;
                if hole > 0. && self.color_at(t, u, v).w < hole {
                    continue;
                }
                far = k;
                h = Some(Hit { t: k, tri: n.left + i, u, v });
                if any {
                    return h;
                }
            }
        }
        h
    }
    fn sky_at(&self, d: V3) -> V3 {
        if d.y < 0. { self.ground * (0.5 / PI) } else { self.sky * ((0.8 + 0.35 * d.y) / PI) }
    }
    /// 从 o 朝 d 看过去有多亮，还要再弹几次。另外回第一下碰到的是不是背面
    fn look(&self, o: V3, d: V3, rnd: &mut Rng, left: u32) -> (V3, bool) {
        let Some(h) = self.trace(o, d, false) else { return (self.sky_at(d), false) };
        let t = &self.tris[h.tri];
        let m = self.material(t);
        let away = t.n.dot(d) > 0.;
        let back = away && m.side == 0;
        let c = self.color_at(t, h.u, h.v);
        let c = v3(c.x, c.y, c.z);
        if !m.lit {
            return (below(c, 3.), back);
        }
        if back {
            return (V3::default(), true);
        }
        let n = if away { t.n * -1. } else { t.n };
        let at = o + d * h.t + n * 0.004;
        let mut e = V3::default();
        let k = n.dot(self.sun_dir);
        if k > 0. && self.trace(at, self.sun_dir, true).is_none() {
            e = self.sun * k;
        }
        if left > 0 {
            // 随便挑个方向接着看
            let (r, a) = (rnd.next().sqrt(), rnd.next() * 2. * PI);
            let (x, y) = across(n);
            let to = x * (r * a.cos()) + y * (r * a.sin()) + n * (1. - r * r).max(0.).sqrt();
            e = e + self.look(at, to, rnd, left - 1).0 * PI;
        } else {
            e = e + self.sky * 0.3;
        }
        let glow = below(v3(m.emissive.x, m.emissive.y, m.emissive.z), 3.);
        (times(below(c, 0.9), e) * (1. / PI) + glow, back)
    }
    /// 这个点从四面八方来多少光
    fn probe(&self, o: V3, seed: u32, rays: u32) -> Probe {
        let mut rnd = Rng(seed.wrapping_mul(2654435761) | 1);
        (0..4).for_each(|_| _ = rnd.next());
        let (spin, slip) = (rnd.next() * 2. * PI, rnd.next());
        let mut p = Probe::zeroed();
        let mut inside = 0;
        for r in 0..rays {
            let h = 1. - 2. * (r as f32 + slip) / rays as f32;
            let (a, c) = (r as f32 * 2.399_963_1 + spin, (1. - h * h).max(0.).sqrt());
            let d = v3(a.cos() * c, h, a.sin() * c);
            let (l, back) = self.look(o, d, &mut rnd, 2);
            inside += u32::from(back);
            p.add(&Probe { sum: l, dx: l * d.x, dy: l * d.y, dz: l * d.z, ok: 0 }, 1.);
        }
        p = p.scaled(1. / rays as f32);
        p.ok = u32::from((inside as f32) < rays as f32 * 0.2);
        p
    }
}

/// 平均有多亮；乘上方向的 x、y、z 以后的平均
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Probe {
    sum: V3,
    dx: V3,
    dy: V3,
    dz: V3,
    /// 0：埋在墙里，不能用
    ok: u32,
}
impl Probe {
    fn add(&mut self, q: &Probe, k: f32) {
        (self.sum, self.dx) = (self.sum + q.sum * k, self.dx + q.dx * k);
        (self.dy, self.dz) = (self.dy + q.dy * k, self.dz + q.dz * k);
    }
    fn scaled(&self, k: f32) -> Probe {
        Probe { sum: self.sum * k, dx: self.dx * k, dy: self.dy * k, dz: self.dz * k, ok: self.ok }
    }
}

/// 埋在墙里的点拿旁边的补上；再和旁边的匀一匀，去掉斑点
fn mend(all: &mut [Probe], [nx, ny, nz]: [usize; 3]) {
    const LAST: u32 = 6;
    for pass in 0..=LAST {
        let was = all.to_owned();
        for (i, to) in all.iter_mut().enumerate() {
            if (was[i].ok != 0) != (pass == LAST) {
                continue;
            }
            let (x, y, z) = (i % nx, i / nx % ny, i / nx / ny);
            let mut p = Probe::zeroed();
            let mut sum = 0.;
            if pass == LAST {
                p.add(&was[i], 4.);
                sum = 4.;
            }
            let beside = [
                (x + 1 < nx, i + 1),
                (x > 0, i.wrapping_sub(1)),
                (y + 1 < ny, i + nx),
                (y > 0, i.wrapping_sub(nx)),
                (z + 1 < nz, i + nx * ny),
                (z > 0, i.wrapping_sub(nx * ny)),
            ];
            for (_, k) in beside.into_iter().filter(|&(inside, k)| inside && was[k].ok != 0) {
                p.add(&was[k], 1.);
                sum += 1.;
            }
            if sum > 0. {
                *to = Probe { ok: 1, ..p.scaled(1. / sum) };
            }
        }
    }
}

/// 算过的放在程序旁边，名字里有记号
fn kept(key: u32) -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name(format!("bake-{key:08x}.bin"))
}

impl Renderer {
    /// 场景里第 i 张贴图的点。换过图的用换上的那张
    pub(crate) fn pixels(&mut self, i: usize) -> Arc<Picture> {
        let pic = self.tex[i].pic.get_or_insert_with(|| self.scene.picture(i).unwrap_or_else(|| fail("场景包里有贴图解不开，请重新导出")).into());
        pic.clone()
    }

    /// 算好这片地方的反弹光：每隔 cell 米一个点，从地面算到 tall 米高，每个点看 rays 个方向。改过场景、太阳、光以后要重算
    pub fn bake(&mut self, area: Rect, cell: f32, tall: f32, rays: u32) -> Result<()> {
        if area.x1 - area.x0 < 1. || area.z1 - area.z0 < 1. || cell < 0.1 || tall < 0. || rays == 0 {
            return Err("范围至少 1 米，间隔至少 0.1 米，方向至少一个".into());
        }
        let many = |d: f32| (d / cell) as usize + 1;
        let size = [many(area.x1 - area.x0), many(tall), many(area.z1 - area.z0)];
        let n = size.iter().fold(1usize, |a, &b| a.saturating_mul(b));
        if size.iter().any(|&k| k > 2048) || n > 8_000_000 {
            return Err("点太多了，间隔放大一点".into());
        }
        let began = Instant::now();
        const OUT: f32 = 14.; // 外面这么多米里的东西也要算，它们会挡光
        let misses = |x0: f32, x1: f32, z0: f32, z1: f32| x1 < area.x0 - OUT || x0 > area.x1 + OUT || z1 < area.z0 - OUT || z0 > area.z1 + OUT;
        let s = &self.scene;
        let mut need = vec![false; s.textures.len()];
        let mut tris = vec![];
        for (draw, d) in s.draws.iter().enumerate() {
            let m = &s.materials[d.mat];
            let (c, r) = (d.center, d.radius);
            // 种出来的草不算
            if d.attach != Attach::Static || m.transparent || (d.flags & CAST == 0 && d.flags & CARDS != 0) || misses(c.x - r, c.x + r, c.z - r, c.z + r) {
                continue;
            }
            for copy in d.first_instance as usize..(d.first_instance + d.instance_count) as usize {
                for at in d.indices().step_by(3) {
                    let [a, b, c] = [0, 1, 2].map(|k| s.instances[copy].point(s.vertex(d, at + k).pos));
                    let (lo, hi, n) = (a.min(b).min(c), a.max(b).max(c), (b - a).cross(c - a));
                    if misses(lo.x, hi.x, lo.z, hi.z) || n.length() < 1e-9 {
                        continue;
                    }
                    tris.push(Tri { a, e: b - a, f: c - a, n: n.normalize(), draw, at, copy });
                    if let Some(t) = m.tex {
                        need[t] = true;
                    }
                }
            }
        }
        if tris.is_empty() {
            return Err("这里什么都没有".into());
        }
        let pics: Vec<_> = need.iter().enumerate().map(|(i, &on)| on.then(|| self.pixels(i))).collect();
        let (look, of) = (&self.look, |l: &Lamp, k: f32| hex(l.color) * (l.power * k));
        let mut w = World {
            s: &self.scene,
            pics,
            tris,
            nodes: vec![],
            linear: std::array::from_fn(|i| linear(i as u8)),
            sun_dir: look.from.normalize(),
            sun: of(&look.sun, SUN),
            sky: of(&look.sky, 1.) + of(&look.fill, 0.3),
            ground: of(&look.ground, 1.),
        };
        // 同样的场景、同样的光算过一次就存着，下次直接读
        let add = |k: u32, data: &[u8]| crc32(k, data);
        let mut key = add(0, bytemuck::bytes_of(&[area.x0, area.x1, area.z0, area.z1, cell, tall, rays as f32]));
        key = add(key, bytemuck::cast_slice(&[w.sun_dir, w.sun, w.sky, w.ground]));
        for t in &w.tris {
            let m = w.material(t);
            key = add(key, bytemuck::cast_slice(&[t.a, t.e, t.f]));
            key = add(key, bytemuck::cast_slice(&[m.color, m.emissive, m.uv]));
            key = add(key, &(m.tex.map_or(-1, |t| t as i32)).to_le_bytes());
        }
        for p in w.pics.iter().flatten() {
            key = add(key, p.px());
        }
        let kept = kept(key);
        let mut all = vec![Probe::zeroed(); n];
        match std::fs::read(&kept) {
            Ok(f) if f.len() == size_of_val(&all[..]) => bytemuck::cast_slice_mut(&mut all).copy_from_slice(&f),
            _ => {
                w.build();
                let [nx, ny, _] = size;
                const PIECE: usize = 256;
                let pieces = std::sync::Mutex::new(all.chunks_mut(PIECE).enumerate());
                let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
                std::thread::scope(|s| {
                    for _ in 0..threads {
                        s.spawn(|| {
                            while let Some((k, piece)) = { pieces.lock().unwrap_or_else(|e| e.into_inner()).next() } {
                                for (i, p) in piece.iter_mut().enumerate() {
                                    let i = k * PIECE + i;
                                    let (x, y, z) = (i % nx, i / nx % ny, i / nx / ny);
                                    let o = v3(area.x0 + x as f32 * cell, 0.06 + y as f32 * cell, area.z0 + z as f32 * cell);
                                    *p = w.probe(o, i as u32, rays);
                                }
                            }
                        });
                    }
                });
                let _ = std::fs::write(&kept, bytemuck::cast_slice::<_, u8>(&all)); // 存不下就下次重算
            }
        }
        let triangles = w.tris.len();
        mend(&mut all, size);
        // 红、绿、蓝各一份，每个点存「各方向平均」和「偏向哪边」
        let mut data = Vec::with_capacity(n * EACH);
        for c in 0..3 {
            for p in &all {
                let turn = |v: V3| axis(v, c) * 2. * PI;
                data.extend([axis(p.sum, c) * PI, turn(p.dx), turn(p.dy), turn(p.dz)].map(to_half));
            }
        }
        let [nx, ny, nz] = size.map(|k| k as f32);
        self.put_light(v4(area.x0, 0.06, area.z0, cell), v4(nx, ny, nz, 1.), data);
        println!("bake {n} 个点，{triangles} 个三角形，{:.1} 秒，{:.1} MB", began.elapsed().as_secs_f64(), (n * EACH * 2) as f64 / 1048576.);
        Ok(())
    }

    fn put_light(&mut self, lo: V4, dim: V4, data: Vec<u16>) {
        let size = [dim.x as u32, dim.y as u32, dim.z as u32];
        let one = data.len() / 3;
        let mut cmd = self.dev.commands();
        let maps = [0, 1, 2].map(|c| self.dev.volume(&mut cmd, size, &data[one * c..one * (c + 1)]));
        cmd.submit();
        self.light = crate::render::Baked { maps, data, lo, dim };
    }

    /// 场景包和太阳的记号：换了场景或者换了光，算好的就不能用了
    fn light_key(&self) -> u32 {
        let l = &self.look;
        let mut k = crc32(crc32(0, &self.scene.file), bytemuck::bytes_of(&l.from));
        for lamp in [&l.sun, &l.sky, &l.ground, &l.fill] {
            k = crc32(crc32(k, &lamp.color.to_le_bytes()), &lamp.power.to_le_bytes());
        }
        k
    }
    /// bake 算好的存成文件，下次用 load_light 直接读
    pub fn save_light(&self, path: &str) -> Result<()> {
        if self.light.data.is_empty() {
            return Err("还没算过反弹光，先用 bake".into());
        }
        let mut f = [MARK, self.light_key()].map(u32::to_le_bytes).concat();
        f.extend(bytemuck::cast_slice::<V4, u8>(&[self.light.lo, self.light.dim]));
        f.extend(bytemuck::cast_slice::<u16, u8>(&self.light.data));
        std::fs::write(path, f).map_err(|e| format!("反弹光存不了：{path}（{e}）"))
    }
    /// 不是照这个场景、这个太阳和光算的，不用，回错
    pub fn load_light(&mut self, path: &str) -> Result<()> {
        let f = picture::read_file(path)?;
        let (lo, dim, data) = unpack(&f, self.light_key()).map_err(|why| format!("{why}：{path}"))?;
        self.put_light(lo, dim, data);
        Ok(())
    }
}

/// 存好的反弹光。文件可能是坏的，每个数都先查
fn unpack(f: &[u8], key: u32) -> Result<(V4, V4, Vec<u16>)> {
    const HEAD: usize = 40;
    let (head, body) = f.split_at_checked(HEAD).ok_or("反弹光的文件不完整")?;
    let [mark, made]: [u32; 2] = bytemuck::pod_read_unaligned(&head[..8]);
    let [lo, dim]: [V4; 2] = bytemuck::pod_read_unaligned(&head[8..]);
    if mark != MARK {
        return Err("这不是存好的反弹光".into());
    }
    if made != key {
        return Err("换过场景或者改过光，反弹光要重新算".into());
    }
    let fits = |v: f32| (1. ..=2048.).contains(&v) && v.fract() == 0.;
    let want = [dim.x, dim.y, dim.z].into_iter().filter(|&v| fits(v)).fold(1usize, |a, b| a * b as usize);
    let sound = [dim.x, dim.y, dim.z].into_iter().all(fits) && [lo.x, lo.y, lo.z].into_iter().all(f32::is_finite) && lo.w > 0. && lo.w.is_finite();
    if !sound || body.len() != want * EACH * 2 {
        return Err("反弹光的文件坏了".into());
    }
    Ok((lo, v4(dim.x, dim.y, dim.z, 1.), bytemuck::pod_collect_to_vec(body)))
}

/// 现在的光，脚本里的 real 打出来
pub(crate) fn tell_real(l: &crate::render::Look) {
    println!("real {} 影子软 {} 反弹光 {} 反光 {} 透光 {}", Short(l.real), Short(l.soft), Short(l.bounce), Short(l.shine), Short(l.thru));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn light_file() {
        let (lo, dim) = (v4(-1., 0.06, 2., 0.5), v4(2., 1., 2., 1.));
        let mut f = [MARK, 7].map(u32::to_le_bytes).concat();
        f.extend(bytemuck::cast_slice::<V4, u8>(&[lo, dim]));
        f.extend(vec![1u8; 4 * EACH * 2]);
        assert!(unpack(&f, 7).is_ok_and(|(l, d, data)| (l, d, data.len()) == (lo, dim, 4 * EACH)));
        assert!(unpack(&f, 8).is_err());
        for n in 0..f.len() {
            assert!(unpack(&f[..n], 7).is_err());
        }
        // 大小写成别的数都不能收
        for at in (24..36).step_by(4) {
            for v in [0., -1., 1.5, 4096., f32::NAN, f32::INFINITY] {
                let mut g = f.clone();
                g[at..at + 4].copy_from_slice(&f32::to_le_bytes(v));
                assert!(unpack(&g, 7).is_err(), "{at} {v}");
            }
        }
    }
    #[test]
    fn halves() {
        for h in (0..0x7c00u16).chain(0x8400..0xfc00) {
            let back = to_half(from_half(h));
            assert!(back == h || h < 0x400, "{h:x}");
        }
        assert_eq!(to_half(1e9), 0x7bff);
    }
}
