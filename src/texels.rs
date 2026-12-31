//! 重画贴图之前查的：哪些贴图拉长了、太糊、太细，一张贴图用在哪
use crate::art::{What, most_first};
use crate::render::{FOV, Renderer, View};
use nivos_core::parts::{Part, Target, inner};
use nivos_core::*;
use std::collections::{BTreeMap, BTreeSet};

/// 同一张贴图、同一行画的。点很多，用双精度加
#[derive(Clone)]
struct Row {
    parts: u32,
    area: f64,
    /// 量得出每米几个点的有多少平方米
    sized: f64,
    across: f64,
    down: f64,
    low: f64,
    high: f64,
    /// 哪样东西占了多少
    things: BTreeMap<usize, f64>,
    /// 哪样东西、在第几处看见的多少
    stands: BTreeMap<(usize, usize), u32>,
}
impl Default for Row {
    fn default() -> Row {
        Row { parts: 0, area: 0., sized: 0., across: 0., down: 0., low: 1e9, high: 0., things: BTreeMap::new(), stands: BTreeMap::new() }
    }
}
/// 最多的那个，一样多的取前面的
fn top<K: Copy + Ord>(all: &BTreeMap<K, f64>) -> Option<K> {
    all.iter().rev().max_by(|a, b| a.1.total_cmp(b.1)).map(|(&k, _)| k)
}
impl Row {
    fn add(&mut self, area: f64, across: f32, down: f32) {
        self.area += area;
        if across > 0. {
            self.sized += area;
            self.across += f64::from(across.ln()) * area;
            self.down += f64::from(down.ln()) * area;
        }
    }
    /// 加上一件
    fn take(&mut self, p: &Row, thing: Option<usize>) {
        self.parts += 1;
        self.area += p.area;
        self.sized += p.sized;
        self.across += p.across;
        self.down += p.down;
        if let Some(t) = thing {
            *self.things.entry(t).or_default() += p.area;
        }
        if p.sized > 0. {
            let each = ((p.across + p.down) / 2. / p.sized).exp();
            (self.low, self.high) = (self.low.min(each), self.high.max(each));
        }
    }
    fn dense(&self) -> String {
        if self.sized == 0. {
            return if self.area > 0. { "，整片只用了图上一个点或一条线".into() } else { String::new() };
        }
        if self.high - self.low < 1. { format!("，每米 {:.0} 点", self.low) } else { format!("，每米 {:.0} 到 {:.0} 点", self.low, self.high) }
    }
    /// 占得最多的那一样
    fn place(&self, s: &Scene) -> String {
        top(&self.things).map_or(String::new(), |t| s.things()[t].label())
    }
}

impl Renderer {
    /// 这一件的贴图铺得多密，每个三角形的（面积, 横着每米几个点, 竖着每米几个点）加起来
    fn texels(&self, p: &Part, tex: usize) -> Row {
        let mut out = Row::default();
        let s = &self.scene;
        let d = &s.draws[p.draw];
        let (m, x) = (&s.materials[d.mat], &self.tex[tex]);
        let (ku, kv) = (m.uv.x * x.kx * x.w as f32, m.uv.y * x.ky * x.h as f32); // 换过的图按换上去的算
        for k in p.range().step_by(3) {
            let o = s.corner(p, k);
            let (e, f) = (s.corner(p, k + 1) - o, s.corner(p, k + 2) - o);
            let area = e.cross(f).length() / 2.;
            if area < 1e-8 {
                continue;
            }
            let [a, b, c] = [0, 1, 2].map(|i| s.vertex(d, k + i).uv);
            let (u1, v1, u2, v2) = ((b[0] - a[0]) * ku, (b[1] - a[1]) * kv, (c[0] - a[0]) * ku, (c[1] - a[1]) * kv);
            let det = (u1 * v2 - u2 * v1).abs();
            let (mu, mv) = ((e * v2 - f * v1).length(), (f * u1 - e * u2).length());
            let sized = det > 1e-4 && mu > 0. && mv > 0.; // 不然整片只用了图上一个点、一条线
            let (across, down) = if sized { (det / mu, det / mv) } else { (0., 0.) };
            out.add(f64::from(area), across, down);
        }
        out
    }

    /// 这些画面上，哪些贴图拉长了、太糊、太细
    pub(crate) fn sharp(&mut self, views: &[View], most: usize) -> Result<()> {
        if !self.scene.origins_why.is_empty() {
            return Err(self.scene.origins_why.clone());
        }
        // 只算画面上看得见的点：藏在屋顶底下、背面的贴图再糊也不要紧
        struct Spot {
            tex: usize,
            part: Option<usize>,
            view: usize,
            across: f32,
            down: f32,
        }
        let mut spots = vec![];
        let (w, h) = (self.canvas.w, self.canvas.h);
        self.resize((180 * w / h).max(16), 180);
        let mut near = vec![]; // 每处的画面上，角色那里一米占几个点
        for (i, v) in views.iter().enumerate() {
            near.push(1080. / (2. * (FOV / 2.).tan() * (v.pet_pos - v.eye).dot((v.target - v.eye).normalize()).max(0.1)));
            let dots = self.ask(v);
            for d in dots.iter().filter(|d| d.mx > 0. && d.my > 0.) {
                let What::Draw(k) = d.what() else { continue };
                let draw = &self.scene.draws[k];
                if let Some(t) = self.scene.materials[draw.mat].tex.filter(|_| draw.flags & CARDS == 0) {
                    spots.push(Spot { tex: t, part: d.part(&self.scene), view: i, across: self.tex[t].w as f32 / d.mx, down: self.tex[t].h as f32 / d.my });
                }
            }
        }
        self.resize(w, h);
        if spots.is_empty() {
            return Err("画面上没有铺了贴图的东西".into());
        }
        let s = &self.scene;
        let mut dense: Vec<f32> = spots.iter().map(|s| (s.across * s.down).sqrt()).collect();
        dense.sort_by(f32::total_cmp);
        near.sort_by(f32::total_cmp);
        let at = |share: f64| dense[(share * (dense.len() - 1) as f64) as usize];
        let mid = at(0.5);
        println!(
            "sharp 看了 {} 处的画面：贴图每米 {mid:.0} 点（中间值），九成在 {:.0} 到 {:.0} 之间；1080 高的画面上，角色那里一米占 {:.0} 点",
            views.len(),
            at(0.05),
            at(0.95),
            near[near.len() / 2]
        );

        let mut rows: [BTreeMap<(usize, &str), Row>; 3] = Default::default();
        let mut sum = [0; 3];
        for q in &spots {
            let (least, other) = (q.across.min(q.down), q.across.max(q.down));
            // 拉长：一个方向不到中间的一半，另一个方向是它的 3 倍以上。糊：两个方向平均不到一半。细：两个方向都超过两倍。只有一个方向太密的是薄薄的侧边，看不出来，不算
            let k = if least < mid / 2. && other > 3. * least {
                0
            } else if (least * other).sqrt() < mid / 2. {
                1
            } else if least > mid * 2. {
                2
            } else {
                continue;
            };
            let Some(part) = q.part else { continue };
            sum[k] += 1;
            let row = rows[k].entry((q.tex, inner(&s.origins[s.parts()[part].by].who))).or_default();
            row.add(1., least, other);
            if let Some(thing) = s.thing_of(part) {
                *row.things.entry(thing).or_default() += 1.;
                *row.stands.entry((thing, q.view)).or_default() += 1;
            }
        }
        let all = spots.len() as f64;
        for ((what, rows), sum) in ["拉长了", "太糊", "太细"].into_iter().zip(rows).zip(sum) {
            println!("sharp {what}：占看得见的 {:.1}%", f64::from(sum) * 100. / all);
            let list = most_first(rows, |r| r.area);
            // 不到万分之五的看不出来
            let shown = list.iter().take(most).take_while(|(_, r)| r.area > all * 5e-4).count();
            for ((tex, who), r) in &list[..shown] {
                // 站在哪里看得见最多
                let thing = top(&r.things).unwrap_or(0);
                let seen: BTreeMap<usize, f64> = r.stands.range((thing, 0)..(thing + 1, 0)).map(|(&(_, view), &n)| (view, f64::from(n))).collect();
                let stand = views[top(&seen).unwrap_or(0)].pet_pos;
                println!(
                    "sharp   占 {:.2}%，稀的方向每米 {:.0} 点，密的 {:.0} 点：贴图 {tex}（{}x{}），{who}，最多的一处 {}，站在 {:.1} {:.1} 看得见",
                    r.area * 100. / all,
                    (r.across / r.sized).exp(),
                    (r.down / r.sized).exp(),
                    self.tex[*tex].w,
                    self.tex[*tex].h,
                    r.place(s),
                    stand.x,
                    stand.z
                );
            }
            if shown < list.len() {
                println!("sharp   还有 {} 种更少的没列", list.len() - shown);
            }
        }
        Ok(())
    }

    /// 第 i 张贴图用在哪
    pub(crate) fn uses(&self, i: i64) -> Result<()> {
        let i = self.known(i)?;
        let s = &self.scene;
        if !s.origins_why.is_empty() {
            return Err(s.origins_why.clone());
        }
        let mut rows: BTreeMap<&str, Row> = BTreeMap::new();
        let mut also: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new(); // 同一行还画了哪些贴图
        let (mut parts, mut area) = (0, 0.);
        for (k, p) in s.parts().iter().enumerate().filter(|(_, p)| !p.gone && p.from < p.to) {
            let Some(t) = s.materials[s.draws[p.draw].mat].tex else { continue };
            let who = inner(&s.origins[p.by].who);
            also.entry(who).or_default().insert(t);
            if t != i {
                continue;
            }
            let one = self.texels(p, t);
            parts += 1;
            area += one.area;
            rows.entry(who).or_default().take(&one, s.thing_of(k));
        }
        println!("uses {i}（{}x{}）{parts} 件在用，一共 {area:.1} 平方米，是 {} 行画的", self.tex[i].w, self.tex[i].h, rows.len());
        let list = most_first(rows, |r| r.area);
        const MOST: usize = 10;
        for (who, r) in list.iter().take(MOST) {
            print!("uses   {who}：{} 件，{:.1} 平方米{}，最大一处 {}", r.parts, r.area, r.dense(), r.place(s));
            let others: Vec<String> = also[who].iter().filter(|&&t| t != i).map(usize::to_string).collect();
            if !others.is_empty() {
                let more = if others.len() > 6 { "…" } else { "" };
                print!("；这一行还画了另外 {} 张：{}{more}", others.len(), others[..others.len().min(6)].join("、"));
            }
            println!();
        }
        if list.len() > MOST {
            println!("uses   还有 {} 行更小的没列", list.len() - MOST);
        }
        Ok(())
    }

    /// 反过来：这样东西用了哪些贴图
    pub(crate) fn uses_by(&self, t: &Target) -> Result<()> {
        let s = &self.scene;
        let (ids, partly) = s.choose(t)?;
        let tex = |p: &Part| s.materials[s.draws[p.draw].mat].tex;
        let mut total: BTreeMap<Option<usize>, u32> = BTreeMap::new(); // 全场景有几件在用
        for p in s.parts().iter().filter(|p| !p.gone && p.from < p.to) {
            *total.entry(tex(p)).or_default() += 1;
        }
        let mut rows: BTreeMap<usize, Row> = BTreeMap::new();
        let mut bare = 0;
        for &i in &ids {
            let p = &s.parts()[i];
            match tex(p) {
                Some(k) => rows.entry(k).or_default().take(&self.texels(p, k), s.thing_of(i)),
                None => bare += 1,
            }
        }
        print!("uses {} {} 件，用了 {} 张贴图", t.word, ids.len(), rows.len());
        if bare > 0 {
            print!("；其中 {bare} 件没有贴图，只有颜色");
        }
        if partly > 0 {
            print!("；还有 {partly} 件只有一部分在圈里，没算");
        }
        println!();
        let list = most_first(rows, |r| r.area);
        const MOST: usize = 12;
        for (i, r) in list.iter().take(MOST) {
            print!("uses   贴图 {i}（{}x{}）{} 件，{:.1} 平方米{}", self.tex[*i].w, self.tex[*i].h, r.parts, r.area, r.dense());
            let elsewhere = total[&Some(*i)].saturating_sub(r.parts);
            if elsewhere > 0 {
                print!("；别处还有 {elsewhere} 件在用");
            }
            println!();
        }
        if list.len() > MOST {
            println!("uses   还有 {} 张更小的没列", list.len() - MOST);
        }
        Ok(())
    }
}
