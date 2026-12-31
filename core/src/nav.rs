//! 寻路：把场景里能走的地方切成小格，找一条绕开障碍的路。自己留着一份障碍，不用一直借着场景，几个线程可以同时查
use crate::math::*;
use crate::scene::*;
use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;

/// 格子的边长，米
const CELL: f32 = 0.2;
/// 离障碍至少这么远才能走，米
const BODY: f32 = 0.22;
/// 最多切成多少格，约 1.6 公里见方
const MOST: usize = 1 << 26;
/// 斜着走一格多长。只取四位小数，不要改：走出来的路和 check.txt 里的数字对得上
#[allow(clippy::approx_constant)]
const SLANT: f32 = 1.4142;

#[derive(Clone, Copy)]
pub struct Circle {
    pub x: f32,
    pub z: f32,
    pub r: f32,
}
impl Circle {
    fn bounds(&self) -> Rect {
        Rect { x0: self.x - self.r, x1: self.x + self.r, z0: self.z - self.r, z1: self.z + self.r }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stand {
    /// 能走
    Open,
    /// 能走但从角色这里过不去
    CutOff,
    /// 在障碍里
    Inside,
    /// 紧挨着障碍
    TooClose,
    /// 在能走的范围外面
    Outside,
}
/// 附近的一个障碍
pub struct Block {
    /// 圆的，bounds 是它的外框
    pub round: bool,
    pub bounds: Rect,
    /// 离边上多远，在里面是 0
    pub dist: f32,
    /// 朝哪个方向
    pub to: V3,
}
/// 查某一点得到的回答，和 route 用的是同一份格子
pub struct Near {
    pub why: Stand,
    /// 最近的、走得到的地方；能走时就是这一点自己。哪里都走不到就是空的
    pub spot: Option<V3>,
    /// 附近的障碍，从近到远
    pub blocks: Vec<Block>,
}

pub struct Spot {
    /// 中心
    pub at: V3,
    /// 多少平方米
    pub size: f32,
    /// 是谁做的，origins 里的第几条；没有记就是空的
    pub from: Option<usize>,
}
/// 看得见的东西和走得到的地方对不对得上
#[derive(Default)]
pub struct Scan {
    /// 看着挡路，其实能穿过去
    pub through: Vec<Spot>,
    /// 走不进去，可是那里什么都看不见
    pub bare: Vec<Spot>,
    /// 能走，可是从角色这里过不去
    pub cut: Vec<Spot>,
}

#[derive(Clone)]
pub struct Nav {
    /// 游戏另外加的圆障碍
    pub circles: Vec<Circle>,
    solid: Vec<Rect>,
    walk: Vec<Rect>,
    /// 照第几版障碍算的
    seen: u32,
    gw: usize,
    gh: usize,
    gx: f32,
    gz: f32,
    /// 0 走不了，其他是第几片连通的地方
    area: Vec<u32>,
}

/// 路的长短。没有不是数的，可以直接排
#[derive(PartialEq)]
struct Cost(f32);
impl Eq for Cost {}
impl PartialOrd for Cost {
    fn partial_cmp(&self, o: &Cost) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Cost {
    fn cmp(&self, o: &Cost) -> Ordering {
        self.0.total_cmp(&o.0)
    }
}

impl Nav {
    /// more：场景包的矩形之外，另外算作障碍的圆
    pub fn new(scene: &Scene, more: Vec<Circle>) -> Nav {
        let mut n = Nav { circles: more, solid: vec![], walk: scene.walk.clone(), seen: 0, gw: 0, gh: 0, gx: 0., gz: 0., area: vec![] };
        n.map(scene);
        n
    }
    /// 场景的障碍变过就重算，没变过不费时间
    pub fn sync(&mut self, scene: &Scene) {
        if self.seen != scene.walls {
            self.map(scene);
        }
    }

    pub fn in_solid(&self, x: f32, z: f32, m: f32) -> bool {
        self.circles.iter().any(|c| (x - c.x).hypot(z - c.z) < c.r + m)
            || self.solid.iter().any(|r| x > r.x0 - m && x < r.x1 + m && z > r.z0 - m && z < r.z1 + m)
    }
    pub fn can_walk(&self, x: f32, z: f32) -> bool {
        !self.in_solid(x, z, BODY) && self.walk.iter().any(|r| r.has(x, z))
    }

    fn map(&mut self, scene: &Scene) {
        self.seen = scene.walls;
        self.solid.clone_from(&scene.solid);
        let mut all = Rect::EMPTY;
        self.walk.iter().for_each(|r| all.grow(*r));
        (self.gx, self.gz) = (all.x0, all.z0);
        let cells = |a: f32, b: f32| ((b - a) / CELL).ceil().max(0.) as usize;
        (self.gw, self.gh) = (cells(all.x0, all.x1), cells(all.z0, all.z1));
        if self.gw.saturating_mul(self.gh) > MOST {
            (self.gw, self.gh) = (0, 0); // 大得离谱，多半是文件坏了：当作哪里都走不了
        }
        const NEW: u32 = u32::MAX;
        self.area = (0..self.gw * self.gh).map(|i| self.middle(i)).map(|m| if self.can_walk(m.x, m.z) { NEW } else { 0 }).collect();
        let (gw, gh, area) = (self.gw, self.gh, &mut self.area);
        let mut n = 0;
        for i in 0..area.len() {
            if area[i] != NEW {
                continue;
            }
            n += 1;
            area[i] = n;
            let mut todo = vec![i];
            while let Some(c) = todo.pop() {
                let (cx, cz) = (c % gw, c / gw);
                for (ok, k) in [(cx > 0, c.wrapping_sub(1)), (cx + 1 < gw, c + 1), (cz > 0, c.wrapping_sub(gw)), (cz + 1 < gh, c + gw)] {
                    if ok && area[k] == NEW {
                        area[k] = n;
                        todo.push(k);
                    }
                }
            }
        }
    }
    fn middle(&self, c: usize) -> V3 {
        v3(self.gx + ((c % self.gw) as f32 + 0.5) * CELL, 0., self.gz + ((c / self.gw) as f32 + 0.5) * CELL)
    }
    fn cell(&self, x: f32, z: f32) -> Option<usize> {
        let (cx, cz) = (((x - self.gx) / CELL).floor(), ((z - self.gz) / CELL).floor());
        (cx >= 0. && cz >= 0. && cx < self.gw as f32 && cz < self.gh as f32).then(|| cz as usize * self.gw + cx as usize)
    }
    /// 能走的那一格
    fn open(&self, x: f32, z: f32) -> Option<usize> {
        self.cell(x, z).filter(|&c| self.area[c] != 0)
    }
    /// 最近的能走的格子；within 不空时只在这一片里找
    fn nearest(&self, x: f32, z: f32, within: Option<u32>) -> Option<usize> {
        let (mut best, mut d) = (None, 1e18);
        for (i, &a) in self.area.iter().enumerate() {
            if a == 0 || within.is_some_and(|w| w != a) {
                continue;
            }
            let m = self.middle(i);
            let q = (m.x - x) * (m.x - x) + (m.z - z) * (m.z - z);
            if q < d {
                (best, d) = (Some(i), q);
            }
        }
        best
    }
    /// 站在这里算哪一格；不在能走的格子里就算最近的那格，一格都没有回空的
    fn stand(&self, x: f32, z: f32) -> Option<usize> {
        self.open(x, z).or_else(|| self.nearest(x, z, None))
    }

    /// (x, z) 能不能走、周围 reach 米内有哪些障碍；from 是角色站的地方，用来判断走不走得到
    pub fn look(&self, x: f32, z: f32, reach: f32, from: V3) -> Near {
        let me = self.stand(from.x, from.z).map(|c| self.area[c]);
        let c = self.cell(x, z);
        let why = match c {
            Some(c) if self.area[c] != 0 => {
                if Some(self.area[c]) == me {
                    Stand::Open
                } else {
                    Stand::CutOff
                }
            }
            _ if self.in_solid(x, z, 0.) => Stand::Inside,
            Some(c) if self.in_solid(self.middle(c).x, self.middle(c).z, BODY) => Stand::TooClose,
            _ => Stand::Outside,
        };
        let spot = if why == Stand::Open { Some(v3(x, 0., z)) } else { me.and_then(|a| self.nearest(x, z, Some(a))).map(|c| self.middle(c)) };
        let rects = self.solid.iter().map(|&r| {
            let to = v3(x.max(r.x0).min(r.x1) - x, 0., z.max(r.z0).min(r.z1) - z);
            Block { round: false, bounds: r, dist: to.length(), to }
        });
        let circles = self.circles.iter().map(|o| {
            let to = v3(o.x - x, 0., o.z - z);
            Block { round: true, bounds: o.bounds(), dist: (to.length() - o.r).max(0.), to }
        });
        let mut blocks: Vec<Block> = rects.chain(circles).filter(|b| b.dist <= reach).collect();
        blocks.sort_by(|a, b| a.dist.total_cmp(&b.dist));
        Near { why, spot, blocks }
    }

    /// 把整个场景查一遍；三张单子都从大到小。tall：角色多高，比它高的东西从头顶过，不算挡路
    pub fn scan(&self, scene: &Scene, from: V3, tall: f32) -> Scan {
        let step = (tall / 2.).min(0.35); // 比这矮的迈得过去
        // 每一格上面有没有东西：body 是角色身子那么高的地方有，any 是只要高出地面就算。记的是哪块网格的第几个三角形
        let size = self.gw * self.gh;
        let (mut body, mut any) = (vec![None::<(u32, u32)>; size], vec![None::<(u32, u32)>; size]);
        for (di, d) in scene.draws.iter().enumerate().filter(|(_, d)| d.attach == Attach::Static) {
            let soft = d.flags & CARDS != 0; // 花草本来就穿得过去；但是丛生的灌木算看得见的东西，贴地的草不算
            let low = if soft { 0.35 } else { 0.1 };
            for k in 0..d.instance_count {
                let m = &scene.instances[(d.first_instance + k) as usize];
                for (t, i) in d.indices().step_by(3).enumerate() {
                    if scene.indices[i] == scene.indices[i + 1] && scene.indices[i + 1] == scene.indices[i + 2] {
                        continue; // 被 hide 藏掉的
                    }
                    let p = [0, 1, 2].map(|c| m.point(scene.vertex(d, i + c).pos));
                    if p[0].y.max(p[1].y).max(p[2].y) < low || p[0].y.min(p[1].y).min(p[2].y) > 2. {
                        continue;
                    }
                    // 在三角形上每隔 8 厘米点一下，看落在哪一格
                    let (a, b) = (p[1] - p[0], p[2] - p[0]);
                    let n = (a.length().max(b.length()).max((b - a).length()) / 0.08).ceil() as i32;
                    for u in 0..=n {
                        for v in 0..=n - u {
                            let at = if n > 0 { p[0] + a * (u as f32 / n as f32) + b * (v as f32 / n as f32) } else { p[0] };
                            if at.y < low || at.y > 2. {
                                continue;
                            }
                            let Some(c) = self.cell(at.x, at.z).filter(|&c| any[c].is_none() || !(soft || body[c].is_some())) else { continue };
                            any[c] = Some((di as u32, t as u32));
                            if !soft && at.y > step && at.y < tall {
                                body[c] = any[c];
                            }
                        }
                    }
                }
            }
        }

        // 挨在一起的格子算一处
        let (gw, gh) = (self.gw as i32, self.gh as i32);
        let group = |test: &dyn Fn(usize) -> bool| {
            let mut out = vec![];
            let mut seen = vec![false; size];
            for i in 0..size {
                if seen[i] || !test(i) {
                    continue;
                }
                let mut todo = vec![i];
                seen[i] = true;
                let (mut x, mut z, mut k) = (0f32, 0f32, 0);
                while k < todo.len() {
                    let c = todo[k];
                    k += 1;
                    let m = self.middle(c);
                    x += m.x;
                    z += m.z;
                    for dz in -1..=1 {
                        for dx in -1..=1 {
                            let (nx, nz) = ((c % self.gw) as i32 + dx, (c / self.gw) as i32 + dz);
                            if nx < 0 || nz < 0 || nx >= gw || nz >= gh {
                                continue;
                            }
                            let q = (nz * gw + nx) as usize;
                            if !seen[q] && test(q) {
                                seen[q] = true;
                                todo.push(q);
                            }
                        }
                    }
                }
                let n = todo.len() as f32;
                // 报最中间那一格，免得弯弯绕绕的一片报到外面去
                let off = |c: usize| (self.middle(c).x - x / n).hypot(self.middle(c).z - z / n);
                let mid = todo.iter().copied().reduce(|a, b| if off(b) < off(a) { b } else { a }).unwrap_or(i);
                let from = body[mid].and_then(|(d, t)| scene.origin_of(d as usize, t));
                out.push(Spot { at: self.middle(mid), size: n * CELL * CELL, from });
            }
            out.sort_by(|a: &Spot, b| b.size.total_cmp(&a.size));
            out
        };
        let home = self.stand(from.x, from.z).map(|c| self.area[c]);
        let area = |c: usize| self.area[c];
        let through = group(&|c| Some(area(c)) == home && body[c].is_some());
        let cut = group(&|c| area(c) != 0 && Some(area(c)) != home);
        // 看不见的墙：角色碰得到的障碍，半米内什么都没有。按格子查，一大块障碍里只有一角有东西也查得出来
        let close = |c: usize, reach: f32, test: &dyn Fn(usize) -> bool| {
            let (n, cx, cz) = ((reach / CELL) as i32, c as i32 % gw, c as i32 / gw);
            (0.max(cz - n)..=(gh - 1).min(cz + n)).any(|z| {
                (0.max(cx - n)..=(gw - 1).min(cx + n))
                    .any(|x| f64::from(x - cx).hypot(f64::from(z - cz)) * f64::from(CELL) <= f64::from(reach) && test((z * gw + x) as usize))
            })
        };
        let mut bare = group(&|c| {
            let m = self.middle(c);
            area(c) == 0 && self.in_solid(m.x, m.z, 0.) && close(c, 0.7, &|q| Some(area(q)) == home) && !close(c, 0.5, &|q| any[q].is_some())
        });
        // 零星一两格多半是方方的障碍比斜着、圆着的东西大出来的角，不算；除非那块障碍从头到尾什么都没有
        let empty = |r: Rect| {
            let mut z = r.z0;
            while z <= r.z1 {
                let mut x = r.x0;
                while x <= r.x1 {
                    if self.cell(x, z).is_some_and(|c| any[c].is_some()) {
                        return false;
                    }
                    x += CELL / 2.;
                }
                z += CELL / 2.;
            }
            true
        };
        bare.retain(|p| {
            let (x, z) = (p.at.x, p.at.z);
            p.size > 3.5 * CELL * CELL
                // 斜着挪的障碍切成的小条不单独算
                || self.solid.iter().any(|&r| (r.x1 - r.x0).min(r.z1 - r.z0) > 0.11 && r.has(x, z) && empty(r))
                || self.circles.iter().any(|o| (x - o.x).hypot(z - o.z) < o.r && empty(o.bounds()))
        });
        Scan { through, bare, cut }
    }

    /// 两点之间能不能直走
    fn clear(&self, a: V3, b: V3) -> bool {
        let n = ((b - a).length() / 0.05).ceil() as i32;
        (0..=n).all(|i| {
            let p = a + (b - a) * (if n > 0 { i as f32 / n as f32 } else { 0. });
            self.open(p.x, p.z).is_some()
        })
    }

    /// 从 (x, z) 到 (tx, tz) 要经过的拐点，最后一个是终点；走不到就去离它最近、走得到的地方。
    /// 已经在终点脚下、或者根本没有能走的地方，就回空的
    pub fn route(&self, x: f32, z: f32, tx: f32, tz: f32) -> Vec<V3> {
        let Some(from) = self.stand(x, z) else { return vec![] };
        let home = self.area[from];
        let mut end = v3(tx, 0., tz);
        let to = match self.cell(tx, tz).filter(|&c| self.area[c] == home) {
            Some(c) => c,
            None => {
                let Some(c) = self.nearest(tx, tz, Some(home)) else { return vec![] };
                end = self.middle(c);
                c
            }
        };
        if (end.x - x).hypot(end.z - z) < 0.15 {
            return vec![]; // 就在脚下
        }

        // A*：八个方向，斜着走时两边都要空，免得蹭墙角
        const DIRS: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];
        const NONE: usize = usize::MAX;
        let (gw, gh) = (self.gw as i32, self.gh as i32);
        let mut cost = vec![1e9f32; self.area.len()];
        let mut prev = vec![NONE; self.area.len()];
        let mut open = BinaryHeap::new();
        let left = |c: usize| {
            let (a, b) = ((c % self.gw).abs_diff(to % self.gw) as f32, (c / self.gw).abs_diff(to / self.gw) as f32);
            a.max(b) + 0.4142 * a.min(b)
        };
        cost[from] = 0.;
        open.push(Reverse((Cost(left(from)), from)));
        while let Some(Reverse((Cost(f), c))) = open.pop() {
            if c == to {
                break;
            }
            if f > cost[c] + left(c) + 1e-3 {
                continue; // 已经有更近的走法
            }
            let (cx, cz) = ((c % self.gw) as i32, (c / self.gw) as i32);
            for (dx, dz) in DIRS {
                let (nx, nz) = (cx + dx, cz + dz);
                if nx < 0 || nz < 0 || nx >= gw || nz >= gh {
                    continue;
                }
                let shut = |x: i32, z: i32| self.area[(z * gw + x) as usize] == 0;
                let slant = dx != 0 && dz != 0;
                if shut(nx, nz) || (slant && (shut(nx, cz) || shut(cx, nz))) {
                    continue;
                }
                let n = (nz * gw + nx) as usize;
                let d = cost[c] + if slant { SLANT } else { 1. };
                if d < cost[n] {
                    cost[n] = d;
                    prev[n] = c;
                    open.push(Reverse((Cost(d + left(n)), n)));
                }
            }
        }
        let mut all = vec![end];
        let mut c = prev[to];
        while c != NONE && c != from {
            all.push(self.middle(c));
            c = prev[c];
        }
        all.reverse();
        // 拉直：能直走就不留中间的拐点
        let mut path = vec![];
        let mut at = v3(x, 0., z);
        for w in all.windows(2) {
            if !self.clear(at, w[1]) {
                path.push(w[0]);
                at = w[0];
            }
        }
        path.push(end);
        path
    }
}
