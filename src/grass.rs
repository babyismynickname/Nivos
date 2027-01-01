//! 立体的草：在一片地方里，地面画着草的地方长出一丛一丛的草叶，根部的颜色照着地面
use crate::bake::{Rng, texel};
use crate::render::Renderer;
use nivos_core::*;
use std::f32::consts::PI;

/// 一片一片来，不然要占很多内存：每片几米
const PATCH: f32 = 30.;
/// 一块一块地种，镜头外的整块不画：每块几米
const BLOCK: f32 = 5.;
/// 看地面时每格几米
const CELL: f32 = 0.04;
/// 每丛几片草叶
const LEAVES: u32 = 7;

/// 连续的起伏，0 到 1
fn noise(x: f32, y: f32) -> f32 {
    let at = |a: i32, b: i32| {
        let n = (a as u32).wrapping_mul(374761393).wrapping_add((b as u32).wrapping_mul(668265263));
        let n = (n ^ n >> 13).wrapping_mul(1274126177);
        ((n ^ n >> 16) & 0xffff) as f32 / 65535.
    };
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (smoothstep(0., 1., x - i as f32), smoothstep(0., 1., y - j as f32));
    (at(i, j) * (1. - u) + at(i + 1, j) * u) * (1. - v) + (at(i, j + 1) * (1. - u) + at(i + 1, j + 1) * u) * v
}

/// 一丛弯弯的草叶，高 1 米，种的时候再缩放
fn clump(rnd: &mut Rng) -> (Vec<Vertex>, Vec<u32>) {
    let (mut verts, mut indices) = (vec![], vec![]);
    for _ in 0..LEAVES {
        let (a, r, h) = (rnd.next() * 2. * PI, rnd.next().sqrt() * 0.11, rnd.within(0.45, 1.));
        let wide = rnd.within(0.013, 0.024);
        let bend = rnd.within(0.15, 0.75) * h * 0.5;
        let dir = a + rnd.within(-0.8, 0.8);
        let tone = rnd.within(0.88, 1.14);
        let face = rnd.next() * 2. * PI;
        let (at, lean, side) = (v3(a.cos() * r, 0., a.sin() * r), v3(dir.cos(), 0., dir.sin()), v3(face.cos(), 0., face.sin()));
        let from = verts.len() as u32;
        // 从根到尖四层，尖上只有一个点
        for (k, widths) in [&[-0.8, 0.8][..], &[-1., 1.], &[-0.72, 0.72], &[0.]].into_iter().enumerate() {
            let t = k as f32 / 3.;
            for w in widths {
                let p = at + v3(0., 1., 0.) * (h * t * (1. - 0.18 * t)) + lean * (bend * t * t) + side * (wide * w);
                let n = (v3(0., 1., 0.) + lean * (0.35 * t)).normalize() * 32767.;
                let c = tone * (0.80 + 0.62 * t); // 根部暗，尖上亮
                verts.push(Vertex {
                    pos: [p.x, p.y, p.z],
                    nrm: [n.x as i16, n.y as i16, n.z as i16, 0],
                    uv: [0., t],
                    col: [c * (1. + 0.10 * t), c, c * (1. - 0.12 * t), t * t * 0.9].map(to_half),
                });
            }
        }
        indices.extend([0, 1, 2, 2, 1, 3, 2, 3, 4, 4, 3, 5, 4, 5, 6].map(|i| from + i));
    }
    (verts, indices)
}

/// 从上往下看到的一格地面
#[derive(Clone, Copy)]
struct Spot {
    y: f32,
    c: V3,
    /// 最上面是画着图的平地
    ground: bool,
    /// 有东西挡着，不长草
    busy: bool,
}
struct Map {
    area: Rect,
    nx: i32,
    nz: i32,
    spots: Vec<Spot>,
}
impl Map {
    fn new(area: Rect) -> Map {
        let (nx, nz) = (((area.x1 - area.x0) / CELL) as i32, ((area.z1 - area.z0) / CELL) as i32);
        let none = Spot { y: -1e9, c: V3::default(), ground: false, busy: false };
        Map { area, nx, nz, spots: vec![none; nx as usize * nz as usize] }
    }
    fn get(&self, x: i32, z: i32) -> Option<&Spot> {
        ((0..self.nx).contains(&x) && (0..self.nz).contains(&z)).then(|| &self.spots[z as usize * self.nx as usize + x as usize])
    }
    /// 这一格是草地的话，是什么颜色、多高
    fn green(&self, x: i32, z: i32) -> Option<&Spot> {
        self.get(x, z).filter(|s| s.ground && !s.busy && s.c.y > s.c.x * 1.12 && s.c.y > s.c.z * 1.5)
    }
}

impl Renderer {
    /// 从上往下看一遍地面：每格最上面是什么颜色，有没有东西挡着
    fn survey(&mut self, area: Rect) -> Map {
        let mut map = Map::new(area);
        for i in 0..self.scene.draws.len() {
            let d = self.scene.draws[i];
            let m = self.scene.materials[d.mat];
            if d.attach != Attach::Static || d.flags & (CARDS | BLADES) != 0 {
                continue;
            }
            let (c, r) = (d.center, d.radius);
            if c.x + r < area.x0 || c.x - r > area.x1 || c.z + r < area.z0 || c.z - r > area.z1 {
                continue;
            }
            let mut pic = None;
            for copy in d.first_instance as usize..(d.first_instance + d.instance_count) as usize {
                for k in d.indices().step_by(3) {
                    let q = [0, 1, 2].map(|j| *self.scene.vertex(&d, k + j));
                    let p = q.map(|q| self.scene.instances[copy].point(q.pos));
                    let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
                    if lo.y > 0.5 || hi.y < -0.3 {
                        continue;
                    }
                    let (e, f) = (p[1] - p[0], p[2] - p[0]);
                    let flat = e.cross(f).normalize().y > 0.98 && hi.y < 0.05 && m.lit && m.anim == 0;
                    let tex = m.tex.filter(|_| flat);
                    let det = e.x * f.z - f.x * e.z;
                    if det.abs() < 1e-9 {
                        continue;
                    }
                    let cells = |lo: f32, hi: f32, from: f32, n: i32| (((lo - from) / CELL) as i32).max(0)..=(((hi - from) / CELL) as i32).min(n - 1);
                    for z in cells(lo.z, hi.z, area.z0, map.nz) {
                        for x in cells(lo.x, hi.x, area.x0, map.nx) {
                            let (dx, dz) = (area.x0 + (x as f32 + 0.5) * CELL - p[0].x, area.z0 + (z as f32 + 0.5) * CELL - p[0].z);
                            let (u, v) = ((dx * f.z - dz * f.x) / det, (dz * e.x - dx * e.z) / det);
                            if u < 0. || v < 0. || u + v > 1. {
                                continue;
                            }
                            let y = p[0].y + u * e.y + v * f.y;
                            let s = &mut map.spots[z as usize * map.nx as usize + x as usize];
                            let Some(tex) = tex else {
                                if y > 0.03 {
                                    s.busy = true;
                                } else if y > s.y {
                                    (s.y, s.ground) = (y, false);
                                }
                                continue;
                            };
                            if y <= s.y {
                                continue;
                            }
                            let pic = pic.get_or_insert_with(|| self.pixels(tex));
                            let at = |i: usize| q[0].uv[i] * (1. - u - v) + q[1].uv[i] * u + q[2].uv[i] * v;
                            let [r, g, b, a] = texel(pic, at(0) * m.uv.x + m.uv.z, at(1) * m.uv.y + m.uv.w);
                            if a < 128 {
                                continue; // 这一层在这里是空的，看下面那层
                            }
                            (s.y, s.ground) = (y, true);
                            s.c = v3(linear(r) * m.color.x, linear(g) * m.color.y, linear(b) * m.color.z);
                        }
                    }
                }
            }
        }
        map
    }

    /// 地上画着草的地方长出立体的草：每平米最多几丛、最高几米
    pub fn grass(&mut self, area: Rect, dense: f32, tall: f32) -> Result<()> {
        if area.x1 - area.x0 < 1. || area.z1 - area.z0 < 1. {
            return Err("范围至少 1 米".into());
        }
        if !(dense > 0. && dense <= 200. && tall > 0. && tall <= 2.) {
            return Err("每平米 1 到 200 丛，高 0 到 2 米".into());
        }
        self.remember();
        let before = self.scene.instances.len();
        let mut rnd = Rng(20261231);
        // 三种草丛：从第几个顶点、indices 第几个起，有几个
        let kinds = [0; 3].map(|_| {
            let (verts, indices) = clump(&mut rnd);
            let s = &mut self.scene;
            let at = (s.verts.len() as u32, s.indices.len() as u32, indices.len() as u32);
            s.verts.extend(verts);
            s.indices.extend(indices);
            at
        });
        let mat = self.scene.materials.len();
        let one = v4(1., 1., 1., 1.);
        let plain = v4(1., 1., 0., 0.);
        self.scene.materials.push(Material {
            tex: None,
            lit: true,
            side: 2,
            transparent: false,
            cut: false,
            anim: 0,
            color: one,
            emissive: V4::default(),
            uv: plain,
        });
        for patch in tiles(area, PATCH) {
            let patch = Rect { x1: patch.x1.min(area.x1), z1: patch.z1.min(area.z1), ..patch };
            if patch.x1 - patch.x0 < 0.1 || patch.z1 - patch.z0 < 0.1 {
                continue;
            }
            let map = self.survey(patch);
            for block in tiles(patch, BLOCK) {
                let mut mine: [Vec<Instance>; 3] = Default::default();
                // 伸到外面的，查地面时会去掉
                for _ in 0..(dense * BLOCK * BLOCK) as u32 {
                    if let Some((kind, i)) = sow(&map, block, tall, &mut rnd) {
                        mine[kind].push(i);
                    }
                }
                let s = &mut self.scene;
                for (all, (vertex_offset, first_index, index_count)) in mine.iter().zip(kinds).filter(|(all, _)| !all.is_empty()) {
                    s.draws.push(Draw {
                        mat,
                        attach: Attach::Static,
                        flags: RECEIVE | CARDS | BLADES,
                        first_index,
                        index_count,
                        first_instance: s.instances.len() as u32,
                        instance_count: all.len() as u32,
                        vertex_offset,
                        center: v3(block.x0 + BLOCK / 2., 0., block.z0 + BLOCK / 2.),
                        radius: BLOCK * 0.72 + 1.,
                    });
                    s.instances.extend(all);
                }
            }
        }
        self.scene.changed();
        println!("grass 种了 {} 丛，每丛 {LEAVES} 片", self.scene.instances.len() - before);
        Ok(())
    }
}

/// 切成 size 米见方的小块，最边上的会伸到外面
fn tiles(a: Rect, size: f32) -> impl Iterator<Item = Rect> {
    let steps = move |from: f32, to: f32| std::iter::successors(Some(from), move |v| Some(v + size)).take_while(move |&v| v < to);
    steps(a.z0, a.z1).flat_map(move |z| steps(a.x0, a.x1).map(move |x| Rect { x0: x, x1: x + size, z0: z, z1: z + size }))
}

/// 在这一块里随便挑一处，长得出草就回哪一种草丛、摆在哪
fn sow(map: &Map, block: Rect, tall: f32, rnd: &mut Rng) -> Option<(usize, Instance)> {
    let (x, z) = (block.x0 + rnd.next() * BLOCK, block.z0 + rnd.next() * BLOCK);
    let (big, turn, pick, hue) = (rnd.next(), rnd.next() * 2. * PI, rnd.next(), rnd.next());
    let patch = noise(x * 0.55, z * 0.55) * 0.65 + noise(x * 1.7 + 40., z * 1.7) * 0.35; // 有的地方密而高，有的地方稀
    let (cx, cz) = (((x - map.area.x0) / CELL) as i32, ((z - map.area.z0) / CELL) as i32);
    if pick > 0.25 + patch * 1.3 {
        return None;
    }
    let y = map.green(cx, cz)?.y;
    // 旁边不是草就矮一点，免得盖住路边和石头
    let beside = [(4, 0), (-4, 0), (0, 4), (0, -4)].into_iter().filter(|&(a, b)| map.green(cx + a, cz + b).is_some()).count();
    if beside < 2 {
        return None;
    }
    let (mut c, mut n) = (V3::default(), 0);
    for b in [-3, 0, 3] {
        for s in [-3, 0, 3].into_iter().filter_map(|a| map.green(cx + a, cz + b)) {
            c = c + s.c;
            n += 1;
        }
    }
    let c = c * (1. / n as f32); // 自己那一格是草，n 至少是 1
    let h = tall * (0.45 + 0.75 * patch) * (0.7 + 0.6 * big) * if beside < 4 { 0.6 } else { 1. };
    let k = (h / 0.2).clamp(0.6, 1.5);
    let (cos, sin) = (turn.cos(), turn.sin());
    let warm = hue > 0.8;
    let t = 0.92 + 0.2 * hue;
    let col = [c.x * t * if warm { 1.25 } else { 1. }, c.y * t * if warm { 1.08 } else { 1. }, c.z * t, 1.];
    let row = [[cos * k, 0., sin * k, x], [0., h, 0., y - 0.01], [-sin * k, 0., cos * k, z]];
    Some((((rnd.next() * 3.) as usize).min(2), Instance { row, col }))
}
