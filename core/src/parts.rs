//! 场景里有哪些东西：照来源把网格分成一件一件，再合成一样一样
use crate::Result;
use crate::math::*;
use crate::scene::*;
use std::collections::{BTreeMap, HashMap};

/// 来源里从里到外隔开每一层
pub const SEP: &str = " ← ";

/// 一条来源画的一件。同一块网格摆了很多处的，一处算一件
#[derive(Clone)]
pub struct Part {
    pub draw: usize,
    /// 第几处；只摆一处的是 0
    pub copy: usize,
    /// 用了 indices 里的哪一段
    pub from: u32,
    pub to: u32,
    /// 被 hide 藏掉了，方框还是藏之前的
    pub gone: bool,
    /// 在场景里占的方框
    pub lo: V3,
    pub hi: V3,
    /// 谁做的，origins 里的第几条
    pub by: usize,
}
impl Part {
    pub fn mid(&self) -> V3 {
        (self.lo + self.hi) * 0.5
    }
    /// 和这个框碰不着
    pub fn misses(&self, lo: V3, hi: V3) -> bool {
        self.hi.x < lo.x || self.lo.x > hi.x || self.hi.y < lo.y || self.lo.y > hi.y || self.hi.z < lo.z || self.lo.z > hi.z
    }
    /// 是不是把整块网格都用了
    pub fn whole(&self, d: &Draw) -> bool {
        self.from == d.first_index && self.to == d.first_index + d.index_count
    }
    pub fn range(&self) -> std::ops::Range<usize> {
        self.from as usize..self.to as usize
    }
    fn key(&self) -> PartKey {
        (self.draw, self.from, self.copy)
    }
}
/// 几件合成的一样东西：同一串来源、挨在一起、大小不超过 8 米。来源里用「 ← 」隔开的，当作从里到外谁调用谁
#[derive(Clone)]
pub struct Thing {
    pub name: String,
    pub parts: Vec<usize>,
    pub lo: V3,
    pub hi: V3,
}
impl Thing {
    /// 写成能直接粘进 hide、move、see 的样子
    pub fn label(&self) -> String {
        label(&self.name, self.lo, self.hi)
    }
    /// 中心的 x、z，和半径
    fn ring(&self) -> (f32, f32, f32) {
        ((self.lo.x + self.hi.x) / 2., (self.lo.z + self.hi.z) / 2., (self.hi.x - self.lo.x).hypot(self.hi.z - self.lo.z) / 2.)
    }
}
/// 脚本里指东西的写法：来源里的文字，后面可以加「@ x z 米」，只要整件都在这个圈里的。文字写 * 是圈里的全部
#[derive(Clone, Default)]
pub struct Target {
    pub word: String,
    pub ring: Option<(f32, f32, f32)>,
}

pub(crate) struct Parts {
    list: Vec<Part>,
    /// 每块网格的第一件在哪
    first: Vec<Option<usize>>,
}
pub(crate) struct Things {
    list: Vec<Thing>,
    /// 每件属于哪样东西
    owner: Vec<Option<usize>>,
}
/// 改之前的每样东西：打出来是什么样、是哪几件
pub(crate) struct Said {
    name: String,
    who: String,
    ring: (f32, f32, f32),
    parts: Vec<PartKey>,
}

/// 来源只留最里面三层，打字用
pub fn brief(who: &str) -> &str {
    who.match_indices(SEP).nth(2).map_or(who, |(at, _)| &who[..at])
}
/// 最里面那一层：真正画它的那一行
pub fn inner(who: &str) -> &str {
    who.split(SEP).next().unwrap_or(who)
}
/// 打出来不要「-0.00」
pub fn tidy(v: f32, least: f32) -> f32 {
    if v.abs() < least { 0. } else { v }
}
/// 来源 @ x z 米。Scene::choose 认得，只会选中这一样
pub fn label(who: &str, lo: V3, hi: V3) -> String {
    let t = |v| tidy(v, 0.005);
    format!("{} @ {:.2} {:.2} {:.1}", brief(who), t((lo.x + hi.x) / 2.), t((lo.z + hi.z) / 2.), ((hi.x - lo.x).hypot(hi.z - lo.z) * 5. + 0.2).ceil() / 10.)
}

/// 来源里有没有这几个字。whole：两头要断开，免得找 tree 找到 street
fn says(s: &str, word: &str, whole: bool) -> bool {
    let letter = |c: Option<u8>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_');
    let (b, w) = (s.as_bytes(), word.as_bytes());
    if !whole {
        return s.contains(word);
    }
    w.len() <= b.len()
        && (0..=b.len() - w.len()).any(|at| {
            b[at..].starts_with(w)
                && !(at > 0 && letter(b.get(at - 1).copied()) && letter(w.first().copied()))
                && !(letter(b.get(at + w.len()).copied()) && letter(w.last().copied()))
        })
}

impl Scene {
    pub fn parts(&self) -> &[Part] {
        &self.all_parts().list
    }
    fn all_parts(&self) -> &Parts {
        self.parts.get_or_init(|| {
            let mut out = Parts { list: vec![], first: vec![None; self.draws.len()] };
            for (k, o) in self.origins.iter().enumerate() {
                let d = &self.draws[o.draw];
                let next = self.origins.get(k + 1).filter(|n| n.draw == o.draw);
                let (from, to) = (d.first_index + o.first * 3, next.map_or(d.first_index + d.index_count, |n| d.first_index + n.first * 3));
                out.first[o.draw].get_or_insert(out.list.len());
                let (mut lo, mut hi) = EMPTY;
                for i in from..to {
                    let p = V3::from(self.vertex(d, i as usize).pos);
                    (lo, hi) = (lo.min(p), hi.max(p));
                }
                for copy in 0..d.instance_count as usize {
                    let m = &self.instances[d.first_instance as usize + copy];
                    let mut p = Part { draw: o.draw, copy, from, to, gone: false, lo: EMPTY.0, hi: EMPTY.1, by: k };
                    for q in 0..8 {
                        let pick = |bit: u32, a: f32, b: f32| if q & bit != 0 { b } else { a };
                        let mut at = m.point([pick(1, lo.x, hi.x), pick(2, lo.y, hi.y), pick(4, lo.z, hi.z)]);
                        match d.attach {
                            Attach::Static => {}
                            Attach::Spin => at = at + self.spin,
                            Attach::Drops => at = at + v3(self.spray.0, 1.2, self.spray.1),
                        }
                        (p.lo, p.hi) = (p.lo.min(at), p.hi.max(at));
                    }
                    if let Some(&(lo, hi)) = self.hidden.get(&p.key()) {
                        (p.gone, p.lo, p.hi) = (true, lo, hi);
                    }
                    out.list.push(p);
                }
            }
            out
        })
    }

    /// indices 第 k 个那一角在场景里的位置；会转的没算转轴
    pub fn corner(&self, p: &Part, k: usize) -> V3 {
        let d = &self.draws[p.draw];
        self.instances[d.first_instance as usize + p.copy].point(self.vertex(d, k).pos)
    }

    /// 在这一件的表面上每隔 gap 米点一下，落在 lo 到 hi 这个框里的叫一次 each
    pub fn touch(&self, p: &Part, lo: V3, hi: V3, gap: f32, mut each: impl FnMut(V3)) {
        if p.gone || p.misses(lo, hi) {
            return;
        }
        for k in p.range().step_by(3) {
            let (a, b, c) = (self.corner(p, k), self.corner(p, k + 1), self.corner(p, k + 2));
            let (e, f) = (b - a, c - a);
            let (most, least) = (a.max(b).max(c), a.min(b).min(c));
            if most.x < lo.x || least.x > hi.x || most.y < lo.y || least.y > hi.y || most.z < lo.z || least.z > hi.z {
                continue;
            }
            let n = ((e.length().max(f.length()).max((f - e).length()) / gap).ceil() as i32).max(1);
            for u in 0..=n {
                for v in 0..=n - u {
                    let t = a + e * (u as f32 / n as f32) + f * (v as f32 / n as f32);
                    if t.x > lo.x && t.x < hi.x && t.y > lo.y && t.y < hi.y && t.z > lo.z && t.z < hi.z {
                        each(t);
                    }
                }
            }
        }
    }

    /// 是 parts() 里的第几件，没有来源就回空的
    pub fn part_at(&self, draw: usize, triangle: u32, copy: usize) -> Option<usize> {
        let o = self.origin_of(draw, triangle)?;
        let all = self.all_parts();
        let first = all.first[draw]?;
        Some(first + (o - all.list[first].by) * self.draws[draw].instance_count as usize + copy).filter(|&i| i < all.list.len())
    }
    /// 是哪样东西；藏掉的、空的不属于哪样
    pub fn thing_of(&self, part: usize) -> Option<usize> {
        self.all_things().owner[part]
    }

    /// 场景改过了。list 打出来的写法记着，改过以后还是指原来那几件
    pub fn changed(&mut self) {
        if let Some(things) = self.things.take() {
            let parts = &self.all_parts().list;
            let said = things.list.iter().map(|t| Said {
                name: brief(&t.name).into(),
                who: t.name.clone(),
                ring: t.ring(),
                parts: t.parts.iter().map(|&i| parts[i].key()).collect(),
            });
            let said: Vec<_> = said.collect();
            self.said.extend(said);
        }
        self.parts.take();
    }

    /// 按 t 找出是哪几件，至少一件。第二个数：文字对得上、但只有一部分在圈里的有几件
    pub fn choose(&self, t: &Target) -> Result<(Vec<usize>, usize)> {
        if !self.origins_why.is_empty() {
            return Err(self.origins_why.clone());
        }
        let parts = self.parts();
        let word = &t.word;
        let covered_all = || format!("「{word}」都已经藏掉了");
        // 直接粘 list 打出来的：就是那一样，不多也不少
        if let Some((x, z, r)) = t.ring {
            let is = |a: (f32, f32, f32), name: &str| (a.0 - x).abs() < 0.006 && (a.1 - z).abs() < 0.006 && (a.2 - r).abs() < 0.13 && name == word;
            let found: Vec<usize> = self.things().iter().filter(|g| is(g.ring(), brief(&g.name))).flat_map(|g| g.parts.iter().copied()).collect();
            if !found.is_empty() {
                return Ok((found, 0));
            }
            // 先前打出来的，后来被挪了、藏了
            for row in self.said.iter().rev().filter(|row| is(row.ring, &row.name)) {
                let was: Vec<usize> = row
                    .parts
                    .iter()
                    .filter_map(|&(draw, from, copy)| self.part_at(draw, from.checked_sub(self.draws.get(draw)?.first_index)? / 3, copy))
                    .filter(|&i| self.origins[parts[i].by].who.ends_with(&row.who))
                    .collect();
                if was.is_empty() {
                    continue; // 放进来的模型撤掉了，编号给了别的
                }
                let found: Vec<usize> = was.into_iter().filter(|&i| !parts[i].gone).collect();
                return if found.is_empty() { Err(covered_all()) } else { Ok((found, 0)) };
            }
        }
        // 从严到宽，前一种一个都没有才用后一种：放进来的模型的文件名、谁做的、那一段代码
        let all = word == "*";
        let placed = format!("place {word}");
        let fits = |o: &Origin, how: usize| match how {
            0 => o.who == placed,
            1 => says(&o.who, word, true),
            2 => says(&o.who, word, false),
            3 => says(&o.code, word, true),
            _ => says(&o.code, word, false),
        };
        let how = if all { 0 } else { (0..4).find(|&how| self.origins.iter().any(|o| fits(o, how))).unwrap_or(4) };
        let (mut found, mut partly, mut covered) = (vec![], 0, false);
        let mut last = None; // 上一条来源对不对得上，免得每一件都查一遍
        for (i, p) in parts.iter().enumerate() {
            let same = match last {
                Some((by, same)) if by == p.by => same,
                _ => all || fits(&self.origins[p.by], how),
            };
            last = Some((p.by, same));
            if !same || (p.from >= p.to && !p.gone) {
                continue;
            }
            if let Some((x, z, r)) = t.ring {
                let (dx, dz) = ((p.lo.x - x).abs().max((p.hi.x - x).abs()), (p.lo.z - z).abs().max((p.hi.z - z).abs()));
                if dx.hypot(dz) > r + 0.01 {
                    partly += usize::from(!p.gone && (x.max(p.lo.x).min(p.hi.x) - x).hypot(z.max(p.lo.z).min(p.hi.z) - z) < r);
                    continue;
                }
            }
            if p.gone { covered = true } else { found.push(i) }
        }
        if !found.is_empty() {
            return Ok((found, partly));
        }
        Err(if covered {
            covered_all()
        } else if t.ring.is_none() {
            format!("来源里没有「{word}」")
        } else if partly > 0 {
            format!("圈里没有完整的「{word}」，有 {partly} 件只伸进来一部分，把圈放大些")
        } else {
            format!("圈里没有「{word}」")
        })
    }

    pub fn things(&self) -> &[Thing] {
        &self.all_things().list
    }
    /// 从最外层的来源开始分：同一串来源、挨在一起的先算一样东西，太大就往里一层再分
    fn all_things(&self) -> &Things {
        self.things.get_or_init(|| {
            let parts = self.parts();
            let mut out = Things { list: vec![], owner: vec![None; parts.len()] };
            let all: Vec<usize> = (0..parts.len()).filter(|&i| !parts[i].gone && parts[i].from < parts[i].to).collect();
            self.split(&all, 1, &mut out);
            out
        })
    }
    fn split(&self, ids: &[usize], depth: usize, out: &mut Things) {
        const BIG: f32 = 8.;
        const CELL: f32 = 0.5;
        let parts = self.parts();
        let mut groups: BTreeMap<&str, (bool, Vec<usize>)> = BTreeMap::new();
        for &i in ids {
            // 来源的最外面 depth 层；没有那么多层就是整串
            let who = self.origins[parts[i].by].who.as_str();
            let (name, whole) = match who.rmatch_indices(SEP).nth(depth - 1) {
                Some((at, _)) if at > 0 => (&who[at + SEP.len()..], false),
                _ => (who, true),
            };
            let g = groups.entry(name).or_insert((true, vec![]));
            g.0 &= whole;
            g.1.push(i);
        }
        for (name, (whole, ids)) in groups {
            // 占了同一格的并到一起
            let mut up: Vec<usize> = (0..ids.len()).collect();
            fn root(up: &mut [usize], mut a: usize) -> usize {
                while up[a] != a {
                    up[a] = up[up[a]];
                    a = up[a];
                }
                a
            }
            let mut cell: HashMap<(i32, i32), usize> = HashMap::new();
            for (k, &i) in ids.iter().enumerate() {
                let p = &parts[i];
                let at = |v: f32| (v / CELL).floor() as i32;
                for z in at(p.lo.z)..=at(p.hi.z) {
                    for x in at(p.lo.x)..=at(p.hi.x) {
                        let other = *cell.entry((z, x)).or_insert(k);
                        if other != k {
                            let (a, b) = (root(&mut up, k), root(&mut up, other));
                            up[a] = b;
                        }
                    }
                }
            }
            let mut piles: BTreeMap<usize, Thing> = BTreeMap::new();
            for (k, &i) in ids.iter().enumerate() {
                let new = || Thing { name: name.into(), parts: vec![], lo: EMPTY.0, hi: EMPTY.1 };
                let t = piles.entry(root(&mut up, k)).or_insert_with(new);
                t.parts.push(i);
                (t.lo, t.hi) = (t.lo.min(parts[i].lo), t.hi.max(parts[i].hi));
            }
            for t in piles.into_values() {
                if !whole && (t.hi.x - t.lo.x).max(t.hi.z - t.lo.z) > BIG {
                    self.split(&t.parts, depth + 1, out);
                    continue;
                }
                for &i in &t.parts {
                    out.owner[i] = Some(out.list.len());
                }
                out.list.push(t);
            }
        }
    }
}
