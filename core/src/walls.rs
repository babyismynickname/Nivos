//! 障碍跟着东西变。场景包里的障碍只是一个个框，没写是谁的，就看原来的框里装着什么
use crate::math::*;
use crate::parts::Part;
use crate::scene::*;
use std::collections::BTreeMap;

/// 一格多大，米
const CELL: f32 = 0.1;
/// 离地这么高的东西才挡路
const LOW: f32 = 0.1;
const HIGH: f32 = 2.;

/// 围起来的地方超过这么多平方米（院子）就不填
const YARD: f32 = 40.;

/// 原来的一个框，里面有哪几件、各占哪些格子
struct Wall {
    r: Rect,
    has: Vec<(usize, Vec<usize>)>,
}
/// 从原来的样子绕原点转、再挪 to
#[derive(Clone, Copy, Default)]
struct Pose {
    to: V3,
    degrees: f32,
}
impl Pose {
    fn moved(&self) -> bool {
        self.to != V3::default() || self.degrees != 0.
    }
}
/// 每改一次都从原来的框重新算，不在改过的上面再改：来回挪、转多少次都不会越积越多
#[derive(Default)]
pub(crate) struct Walls {
    /// 第一次改之前记的
    kept: Option<Kept>,
    /// 第几件 → 挪成什么样
    poses: BTreeMap<usize, Pose>,
}
struct Kept {
    walls: Vec<Wall>,
    /// 原来有几件，后面的是放进来的
    known: usize,
}
/// 刚动的几件，它们原来的框怎么样了
#[derive(Default)]
pub struct Rewall {
    /// 几块跟着走了
    pub took: u32,
    /// 几块留着
    pub left: u32,
    /// 现在挡不挡路
    pub blocks: bool,
}

/// 从 (x, z) 起的一片格子
struct Grid {
    x: f32,
    z: f32,
    w: usize,
    h: usize,
    on: Vec<bool>,
}
impl Grid {
    fn new(r: Rect, more: f32) -> Grid {
        let side = |a: f32, b: f32| ((b - a + more * 2.) / CELL).ceil().max(1.) as usize;
        let (w, h) = (side(r.x0, r.x1), side(r.z0, r.z1));
        Grid { x: r.x0 - more, z: r.z0 - more, w, h, on: vec![false; w * h] }
    }
    fn mark(&mut self, x: f32, z: f32) {
        let at = |v: f32, n: usize| ((v / CELL) as i32).clamp(0, n as i32 - 1) as usize;
        let i = at(z - self.z, self.h) * self.w + at(x - self.x, self.w);
        self.on[i] = true;
    }
    /// 第几格的中心
    fn middle(&self, c: usize) -> (f32, f32) {
        (self.x + ((c % self.w) as f32 + 0.5) * CELL, self.z + ((c / self.w) as f32 + 0.5) * CELL)
    }
    /// 围在里面的也填上：从外面淹进来，淹不到的就是。围起来的地方太大就不填
    fn filled(mut self) -> Grid {
        let (w, h) = (self.w + 2, self.h + 2); // 外面加一圈空的
        let inside = |c: usize| (1..=self.w).contains(&(c % w)) && (1..=self.h).contains(&(c / w));
        let own = |c: usize| (c / w - 1) * self.w + c % w - 1;
        let around = |c: usize| {
            let (i, j) = (c % w, c / w);
            [(i > 0, c.wrapping_sub(1)), (i + 1 < w, c + 1), (j > 0, c.wrapping_sub(w)), (j + 1 < h, c + w)].into_iter().filter(|q| q.0).map(|q| q.1)
        };
        let mut wet = vec![false; w * h];
        let mut todo = vec![0];
        wet[0] = true;
        while let Some(c) = todo.pop() {
            for k in around(c) {
                if !wet[k] && !(inside(k) && self.on[own(k)]) {
                    wet[k] = true;
                    todo.push(k);
                }
            }
        }
        let mut fill = vec![];
        for k in 0..w * h {
            if wet[k] {
                continue;
            }
            // 一片淹不到的：把里面空的格子数一数
            let mut all = vec![k];
            wet[k] = true;
            let (mut empty, mut n) = (0, 0);
            while n < all.len() {
                empty += usize::from(!self.on[own(all[n])]);
                for q in around(all[n]) {
                    if !wet[q] {
                        wet[q] = true;
                        all.push(q);
                    }
                }
                n += 1;
            }
            if empty as f32 * CELL * CELL <= YARD {
                fill.extend(all.into_iter().map(own));
            }
        }
        fill.into_iter().for_each(|c| self.on[c] = true);
        self
    }
    /// 一行里连着的并成一块，上下一样宽的再并
    fn rects(&self) -> Vec<Rect> {
        let mut out: Vec<Rect> = vec![];
        for j in 0..self.h {
            let mut i = 0;
            while i < self.w {
                if !self.on[j * self.w + i] {
                    i += 1;
                    continue;
                }
                let mut k = i;
                while k < self.w && self.on[j * self.w + k] {
                    k += 1;
                }
                let r = Rect { x0: self.x + i as f32 * CELL, x1: self.x + k as f32 * CELL, z0: self.z + j as f32 * CELL, z1: self.z + (j + 1) as f32 * CELL };
                match out.iter_mut().find(|q| (q.x0 - r.x0).abs() + (q.x1 - r.x1).abs() + (q.z1 - r.z0).abs() < 0.01) {
                    Some(up) => up.z1 = r.z1,
                    None => out.push(r),
                }
                i = k;
            }
        }
        out
    }
}

/// 会挡路的件。花草、会转的不算
fn blocks(d: &Draw, p: &Part) -> bool {
    d.attach == Attach::Static && d.flags & CARDS == 0 && p.hi.y > LOW && p.lo.y < HIGH
}
fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    (a1.min(b1) - a0.max(b0)).max(0.)
}
fn spot(x: f32, z: f32, more: f32) -> Rect {
    Rect { x0: x - more, x1: x + more, z0: z - more, z1: z + more }
}

impl Scene {
    /// 第一次改之前调：记下每个框里原来装着谁、各占哪些格子
    pub fn keep_walls(&mut self) {
        if self.moved.kept.is_some() {
            return;
        }
        let parts = self.parts();
        let solids: Vec<usize> = (0..parts.len()).filter(|&i| blocks(&self.draws[parts[i].draw], &parts[i])).collect();
        let wall = |&r: &Rect| {
            let (lo, hi) = (v3(r.x0 - CELL, LOW, r.z0 - CELL), v3(r.x1 + CELL, HIGH, r.z1 + CELL));
            let mut has = vec![];
            for &i in &solids {
                let p = &parts[i];
                if p.hi.x < lo.x || p.lo.x > hi.x || p.hi.z < lo.z || p.lo.z > hi.z {
                    continue;
                }
                let mut g = Grid::new(r, CELL);
                self.touch(p, lo, hi, CELL / 2., |q| g.mark(q.x, q.z));
                let cells: Vec<usize> = (0..g.on.len()).filter(|&k| g.on[k]).collect();
                if !cells.is_empty() {
                    has.push((i, cells));
                }
            }
            Wall { r, has }
        };
        let kept = Kept { walls: self.solid.iter().map(wall).collect(), known: parts.len() };
        self.moved.kept = Some(kept);
    }

    /// 记下这一件绕 mid 转了、又挪了多少
    pub fn pose(&mut self, part: usize, mid: V3, by: V3, degrees: f32) {
        let p = self.moved.poses.entry(part).or_default();
        let (s, c) = radians(degrees).sin_cos();
        let (x, z) = (p.to.x - mid.x, p.to.z - mid.z);
        p.to = v3(c * x + s * z + mid.x + by.x, p.to.y + by.y, c * z - s * x + mid.z + by.z);
        let all = p.degrees + degrees;
        p.degrees = all - 360. * (all / 360.).round_ties_even();
    }
    /// 全部还原以后调。原来的框没变，记下的还能用
    pub fn forget_poses(&mut self) {
        self.moved.poses.clear();
        self.walls += 1;
    }

    /// 这几件在 low 到 high 这么高的地方占了哪些地，切成方块；围起来的里面也算。within 不空就只看这个框里的
    pub fn footprint(&self, ids: &[usize], low: f32, high: f32, within: Option<Rect>) -> Vec<Rect> {
        let parts = self.parts();
        let mut r = Rect::EMPTY;
        for p in ids.iter().map(|&i| &parts[i]).filter(|p| p.lo.y < high && p.hi.y > low) {
            r.grow(Rect { x0: p.lo.x, x1: p.hi.x, z0: p.lo.z, z1: p.hi.z });
        }
        if let Some(w) = within {
            r = Rect { x0: r.x0.max(w.x0), x1: r.x1.min(w.x1), z0: r.z0.max(w.z0), z1: r.z1.min(w.z1) };
        }
        if r.x0 > r.x1 || r.z0 > r.z1 {
            return vec![];
        }
        let mut g = Grid::new(r, 0.);
        let (lo, hi) = (v3(r.x0 - 0.001, low, r.z0 - 0.001), v3(r.x1 + 0.001, high, r.z1 + 0.001));
        for &i in ids {
            self.touch(&parts[i], lo, hi, CELL / 2., |p| g.mark(p.x, p.z));
        }
        g.filled().rects()
    }

    /// 照每件东西现在的样子重算障碍。low、high：离地多高的才挡得住角色。now：刚动的几件
    pub fn rewall(&mut self, now: &[usize], low: f32, high: f32) -> Rewall {
        let Some(kept) = &self.moved.kept else { return Rewall::default() };
        let parts = self.parts();
        let hard = |i: usize| blocks(&self.draws[parts[i].draw], &parts[i]);
        let mut asked = vec![false; parts.len()];
        now.iter().for_each(|&i| asked[i] = true);
        let mut done = vec![false; parts.len()]; // 障碍已经由原来的框代表了
        // 每件现在是什么样：0 没动过，1 藏了，2 起是一起挪的同一批
        let mut kind = vec![0; parts.len()];
        let mut moves = vec![Pose::default(); 2];
        let mut kinds: BTreeMap<[i32; 4], usize> = BTreeMap::new();
        for (&i, p) in &self.moved.poses {
            let key = [p.to.x * 1e3, p.to.y * 1e3, p.to.z * 1e3, p.degrees * 1e2].map(|v| v.round() as i32);
            let k = *kinds.entry(key).or_insert_with(|| {
                moves.push(*p);
                moves.len() - 1
            });
            if i < kind.len() && p.moved() {
                kind[i] = k;
            }
        }
        for (k, p) in kind.iter_mut().zip(parts) {
            if p.gone {
                *k = 1;
            }
        }

        let mut told = Rewall::default();
        let mut solid = vec![];
        for w in &kept.walls {
            let mut count: BTreeMap<usize, usize> = BTreeMap::new(); // 现在是哪一种 → 占几格
            let mut mine = false;
            for (i, cells) in &w.has {
                *count.entry(kind[*i]).or_default() += cells.len();
                mine |= asked[*i];
            }
            let still = count.remove(&0).is_some_and(|n| n > 0);
            // 一样多的取前面的
            let Some((&most, _)) = count.iter().rev().max_by_key(|(_, n)| **n) else {
                solid.push(w.r); // 没动过，或者又挪回原处了
                told.blocks |= mine;
                continue;
            };
            // 动了的占一半以上、而且框没比它们大出多少，框才跟着走。几件叠在同一格只算一格
            let size = Grid::new(w.r, CELL);
            let (mut theirs, mut any) = (vec![false; size.on.len()], vec![false; size.on.len()]);
            let (mut bounds, mut gone) = (Rect::EMPTY, Rect::EMPTY);
            for (i, cells) in &w.has {
                for &c in cells {
                    any[c] = true;
                    let (x, z) = size.middle(c);
                    if kind[*i] == most {
                        theirs[c] = true;
                        bounds.grow(spot(x, z, 0.4));
                    }
                    if kind[*i] != 0 {
                        gone.grow(spot(x, z, 0.));
                    }
                }
            }
            let over = overlap(bounds.x0, bounds.x1, w.r.x0, w.r.x1) * overlap(bounds.z0, bounds.z1, w.r.z0, w.r.z1);
            let whole = (w.r.x1 - w.r.x0) * (w.r.z1 - w.r.z0);
            // 没动的东西还占着哪里：花草也算，免得把一整块菜地当成没东西的
            let mut rest = Rect::EMPTY;
            let mut stay = vec![];
            for (i, p) in parts.iter().enumerate().take(kept.known) {
                let off = p.hi.x < w.r.x0 || p.lo.x > w.r.x1 || p.hi.z < w.r.z0 || p.lo.z > w.r.z1;
                if kind[i] != 0 || self.draws[p.draw].attach != Attach::Static || off {
                    continue;
                }
                self.touch(p, v3(w.r.x0, LOW, w.r.z0), v3(w.r.x1, HIGH, w.r.z1), CELL / 2., |q| rest.grow(spot(q.x, q.z, 0.)));
                if hard(i) {
                    stay.push(i);
                }
            }
            let n = |on: &[bool]| on.iter().filter(|&&on| on).count();
            if rest.x0 > rest.x1 || (n(&theirs) * 2 >= n(&any) && over >= whole * 0.7) {
                told.took += u32::from(mine);
                let p = &moves[most];
                // 没抬没埋的，框整个挪过去；上下动过的照现在的样子另算
                if most > 1 && p.to.y.abs() < 0.05 {
                    solid.extend(turn_rect(w.r, V3::default(), p.to, p.degrees));
                    w.has.iter().filter(|(i, _)| kind[*i] == most).for_each(|(i, _)| done[*i] = true);
                }
                if still {
                    solid.extend(self.footprint(&stay, low, high, Some(w.r))); // 框里没动的东西照自己的样子接着挡
                }
            } else {
                // 主要是别的东西，框留着。动了的原来站在别人外面的话，那一边收到别人的边上
                told.left += u32::from(mine);
                let mut r = w.r;
                if gone.x0 < rest.x0 - CELL * 2. {
                    r.x0 = r.x0.max(rest.x0);
                }
                if gone.x1 > rest.x1 + CELL * 2. {
                    r.x1 = r.x1.min(rest.x1);
                }
                if gone.z0 < rest.z0 - CELL * 2. {
                    r.z0 = r.z0.max(rest.z0);
                }
                if gone.z1 > rest.z1 + CELL * 2. {
                    r.z1 = r.z1.min(rest.z1);
                }
                solid.push(r);
            }
        }
        // 挪过的、放进来的，没有框代表的，照现在的样子算。放进来的一样一样算，排在前面
        let mut loose: BTreeMap<(bool, usize), Vec<usize>> = BTreeMap::new();
        for i in (0..parts.len()).filter(|&i| !done[i] && kind[i] != 1 && hard(i)) {
            if kind[i] != 0 {
                loose.entry((true, kind[i])).or_default().push(i);
            } else if i >= kept.known {
                loose.entry((false, usize::MAX - self.thing_of(i).unwrap_or(0))).or_default().push(i);
            }
        }
        for ids in loose.values() {
            solid.extend(self.footprint(ids, low, high, None));
        }
        told.blocks |= now.iter().any(|&i| done[i] || (kind[i] > 1 && hard(i) && !self.footprint(&[i], low, high, None).is_empty()));
        self.solid = solid;
        self.walls += 1;
        told
    }
}

/// 绕 mid 转，再把 mid 挪到 to；斜着的切成小方块
pub fn turn_rect(r: Rect, mid: V3, to: V3, degrees: f32) -> Vec<Rect> {
    let (s, c) = (radians(degrees).sin(), radians(degrees).cos());
    let mut out = Rect::EMPTY;
    for k in 0..4 {
        let (x, z) = ((if k & 1 != 0 { r.x1 } else { r.x0 }) - mid.x, (if k & 2 != 0 { r.z1 } else { r.z0 }) - mid.z);
        let (px, pz) = (to.x + c * x + s * z, to.z - s * x + c * z);
        out.grow(Rect { x0: px, x1: px, z0: pz, z1: pz });
    }
    if c.abs().min(s.abs()) < 1e-3 {
        return vec![out]; // 正着转，还是一个方块
    }
    let mut g = Grid::new(out, 0.);
    for j in 0..g.h {
        for i in 0..g.w {
            // 转回去看在不在原来的框里
            let (px, pz) = (g.x + (i as f32 + 0.5) * CELL - to.x, g.z + (j as f32 + 0.5) * CELL - to.z);
            let (x, z) = (mid.x + c * px - s * pz, mid.z + s * px + c * pz);
            g.on[j * g.w + i] = x > r.x0 - 0.03 && x < r.x1 + 0.03 && z > r.z0 - 0.03 && z < r.z1 + 0.03;
        }
    }
    g.rects()
}
