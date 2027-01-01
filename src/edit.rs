//! 看清画面里有哪些东西，临时藏掉、挪开、放模型进来。改的是内存里的场景，下次画之前整个重传给显卡
use crate::art::{What, most_first};
use crate::pics::Area;
use crate::render::Renderer;
use crate::util::Short;
use nivos_core::model::load_model;
use nivos_core::parts::{Part, Target, tidy};
use nivos_core::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// 第一次改之前留的一份，给 undo 用
pub(crate) struct Before {
    indices: Vec<u32>,
    instances: Vec<Instance>,
    draws: Vec<Draw>,
    solid: Vec<Rect>,
    verts: usize,
    origins: usize,
    textures: usize,
    materials: usize,
}

/// 画面上的一点属于什么。从上到下排
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Whose {
    Background,
    Pet,
    /// 来源没有记
    Unknown,
    Thing(usize),
}

/// 几件东西在画面上看得见多少
pub(crate) struct Seen {
    /// 几个点
    pub dots: u32,
    pub bounds: Area,
    /// 画面里的那部分被挡住几成，主要是谁挡的
    pub hidden: f32,
    pub who: String,
}

fn bounds(all: &[Part], ids: &[usize]) -> (V3, V3) {
    ids.iter().fold(EMPTY, |(lo, hi), &i| (lo.min(all[i].lo), hi.max(all[i].hi)))
}
/// 离得不远、说得清旁边有什么的
fn small(lo: V3, hi: V3) -> bool {
    (hi.x - lo.x).max(hi.z - lo.z) < 12.
}
fn turned(v: f32) -> i16 {
    snorm(v.clamp(-32767., 32767.))
}

impl Renderer {
    /// 这一块里都有哪些东西，各占多少
    pub(crate) fn list(&mut self, v: &View, a: Area) -> Result<()> {
        if !self.scene.origins_why.is_empty() {
            return Err(self.scene.origins_why.clone());
        }
        let dots = self.ask(v);
        let s = &self.scene;
        let (w, h) = (self.canvas.w, self.canvas.h);
        let (x0, y0, x1, y1) = a.dots(w, h);
        // 几个点，和占的框
        let mut rows: BTreeMap<Whose, (u32, [u32; 4])> = BTreeMap::new();
        for y in y0..y1 {
            for x in x0..x1 {
                let d = &dots[(y * w + x) as usize];
                let whose = match d.what() {
                    What::Nothing => Whose::Background,
                    What::Pet => Whose::Pet,
                    What::Draw(_) => d.part(s).and_then(|p| s.thing_of(p)).map_or(Whose::Unknown, Whose::Thing),
                };
                let (n, b) = rows.entry(whose).or_insert((0, [u32::MAX, u32::MAX, 0, 0]));
                *n += 1;
                *b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
            }
        }
        let all = most_first(rows, |r| f64::from(r.0));
        println!("list {} {} 到 {} {} 有 {} 样东西", Short(a.u0), Short(a.v0), Short(a.u1), Short(a.v1), all.len());
        const MOST: usize = 12;
        for (whose, (n, b)) in all.iter().take(MOST) {
            let (right, down) = (|v: u32| v as f32 / w as f32, |v: u32| v as f32 / h as f32);
            let share = f64::from(*n) * 100. / f64::from((x1 - x0) * (y1 - y0));
            print!("list   {share:.1}% 右 {:.2} 到 {:.2} 下 {:.2} 到 {:.2}：", right(b[0]), right(b[2]), down(b[1]), down(b[3]));
            match whose {
                Whose::Background => println!("背景"),
                Whose::Pet => println!("角色"),
                Whose::Unknown => println!("来源没有记"),
                Whose::Thing(t) => {
                    let t = &s.things()[*t];
                    println!("{}，高 {:.1} 到 {:.1}", t.label(), tidy(t.lo.y, 0.05), tidy(t.hi.y, 0.05));
                }
            }
        }
        if all.len() > MOST {
            println!("list   还有 {} 样更小的没列", all.len() - MOST);
        }
        Ok(())
    }

    /// 在它们表面上撒一把点，给 seen 算被挡住多少
    pub(crate) fn spread(&self, want: &[usize]) -> Vec<V3> {
        let s = &self.scene;
        let mut all = vec![];
        for p in want.iter().map(|&i| &s.parts()[i]) {
            if s.draws[p.draw].attach != Attach::Static {
                continue; // 会转的说不准现在在哪
            }
            for k in p.range().step_by(3) {
                let q = [0, 1, 2].map(|c| s.corner(p, k + c));
                let (e, f) = (q[1] - q[0], q[2] - q[0]);
                let n = ((e.length().max(f.length()).max((f - e).length()) / 0.1).ceil() as i32).max(1);
                for u in 0..n {
                    for v in 0..n - u {
                        all.push(q[0] + e * ((u as f32 + 0.33) / n as f32) + f * ((v as f32 + 0.33) / n as f32));
                    }
                }
            }
        }
        let step = all.len() / 4000 + 1; // 太多了隔几个取一个
        all.into_iter().step_by(step).collect()
    }

    /// 这个镜头下 want 里的几件看得见多少；一个点都看不见回空的
    pub(crate) fn seen(&mut self, v: &View, want: &[usize], skin: &[V3]) -> Option<Seen> {
        let dots = self.ask(v);
        let s = &self.scene;
        let (w, h) = (self.canvas.w, self.canvas.h);
        let mut mine = vec![false; s.parts().len()];
        want.iter().for_each(|&i| mine[i] = true);
        let part: Vec<Option<usize>> = dots.iter().map(|d| d.part(s)).collect();
        let is_mine = |i: usize| part[i].is_some_and(|p| mine[p]);
        let (mut n, mut b) = (0, [u32::MAX, u32::MAX, 0, 0]);
        for i in (0..dots.len()).filter(|&i| is_mine(i)) {
            let (x, y) = (i as u32 % w, i as u32 / w);
            n += 1;
            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
        }
        if n == 0 {
            return None;
        }
        let (right, down) = (|v: u32| v as f32 / w as f32, |v: u32| v as f32 / h as f32);
        let mut out = Seen { dots: n, bounds: Area { u0: right(b[0]), v0: down(b[1]), u1: right(b[2]), v1: down(b[3]) }, hidden: 0., who: String::new() };
        // 被挡住多少：表面上的点投到画面上，那里画的是别的东西、又离镜头更近，就是被挡了。背面被自己挡着的不算
        let vp = self.proj() * Mat::look_at(v.eye, v.target);
        let mut front: BTreeMap<Whose, u32> = BTreeMap::new(); // 哪样东西挡了几个点
        let (mut open, mut shut) = (0, 0);
        for &q in skin {
            let c = vp.mul(q, 1.);
            if c.w <= 0. {
                continue;
            }
            let (x, y) = (((c.x / c.w * 0.5 + 0.5) * w as f32).floor(), ((0.5 - c.y / c.w * 0.5) * h as f32).floor());
            if x < 0. || y < 0. || x >= w as f32 || y >= h as f32 {
                continue;
            }
            let i = y as usize * w as usize + x as usize;
            if is_mine(i) {
                open += 1;
                continue;
            }
            let whose = match dots[i].what() {
                What::Nothing => continue,
                What::Pet => Whose::Pet,
                What::Draw(_) => part[i].and_then(|p| s.thing_of(p)).map_or(Whose::Unknown, Whose::Thing),
            };
            if (dots[i].at - v.eye).length() > (q - v.eye).length() - 0.1 {
                continue;
            }
            shut += 1;
            *front.entry(whose).or_default() += 1;
        }
        if open + shut > 0 {
            out.hidden = shut as f32 / (open + shut) as f32;
        }
        if let Some((whose, _)) = most_first(front, |&n| f64::from(n)).first() {
            out.who = match whose {
                Whose::Thing(t) => s.things()[*t].label(),
                Whose::Pet => "角色".into(),
                _ => "来源没有记的东西".into(),
            };
        }
        Some(out)
    }

    /// 这个框里还有哪些别的东西，从多到少最多 4 样。把三角形每隔几厘米点一下，看落没落在框里
    fn around(&self, skip: &[usize], lo: V3, hi: V3) -> String {
        let s = &self.scene;
        let mut mine = vec![false; s.parts().len()];
        skip.iter().for_each(|&i| mine[i] = true);
        let mut count: BTreeMap<usize, u32> = BTreeMap::new();
        for (i, p) in s.parts().iter().enumerate() {
            if mine[i] || p.gone || p.misses(lo, hi) || s.draws[p.draw].attach != Attach::Static {
                continue;
            }
            let mut n = 0;
            s.touch(p, lo, hi, 0.04, |_| n += 1);
            if let Some(t) = s.thing_of(i).filter(|_| n > 0) {
                *count.entry(t).or_default() += n;
            }
        }
        let mut list: Vec<(u32, usize)> = count.into_iter().map(|(t, n)| (n, t)).collect();
        list.sort_by(|a, b| b.cmp(a));
        let mut out: Vec<String> = list.iter().take(4).map(|&(_, t)| s.things()[t].label()).collect();
        if list.len() > 4 {
            out.push(format!("还有 {} 样", list.len() - 4));
        }
        out.join("；")
    }

    pub(crate) fn remember(&mut self) {
        let s = &self.scene;
        self.before.get_or_insert_with(|| Before {
            indices: s.indices.clone(),
            instances: s.instances.clone(),
            draws: s.draws.clone(),
            solid: s.solid.clone(),
            verts: s.verts.len(),
            origins: s.origins.len(),
            textures: s.textures.len(),
            materials: s.materials.len(),
        });
        self.scene.keep_walls();
        self.stale = true;
    }
    /// 藏掉、挪开、放进来的全部还原
    pub(crate) fn undo(&mut self) {
        let Some(b) = self.before.take() else {
            println!("undo 没有要还原的");
            return;
        };
        let s = &mut self.scene;
        s.changed(); // 记下 list 打出来的写法，要趁场景还是改过的样子
        (s.indices, s.instances, s.draws, s.solid) = (b.indices, b.instances, b.draws, b.solid);
        s.verts.truncate(b.verts);
        s.origins.truncate(b.origins);
        s.textures.truncate(b.textures); // 放进来的模型的贴图
        s.materials.truncate(b.materials);
        s.hidden.clear();
        s.forget_poses();
        self.tex.truncate(b.textures);
        self.stale = true;
        println!("undo 都还原了");
    }

    /// 比这矮的迈得过去，比角色高的从头顶过
    fn stride(&self) -> f32 {
        (self.pet.height / 2.).min(0.35)
    }

    /// 重算障碍，再说一声怎么样了、旁边还有什么没跟着动。blocked：动之前挡不挡路
    fn follow(&mut self, cmd: &str, ids: &[usize], beside: &str, blocked: bool) {
        let (low, high) = (self.stride(), self.pet.height);
        let told = self.scene.rewall(ids, low, high);
        if !beside.is_empty() {
            println!("{cmd}   挨着、没动的：{beside}");
        }
        let how = match (cmd, told.took, told.left) {
            ("move", ..) if told.blocks => "障碍跟着动了，在新地方挡路".into(),
            ("move", ..) => "现在不挡路".into(),
            (_, 0, 0) if blocked => "不挡路了".into(),
            (_, 0, 0) => "它本来就不挡路".into(),
            (_, 0, _) => "障碍没动".into(),
            (_, n, _) => format!("障碍去掉 {n} 块"),
        };
        print!("{cmd}   {how}");
        if told.left > 0 {
            print!("；原来那里有 {} 块障碍主要是别的东西的，留着，那里还走不进去", told.left);
        }
        println!();
    }

    /// 选中的不止一样东西就说一声，免得以为只动了一样
    fn kinds(&self, ids: &[usize]) -> String {
        let all: BTreeSet<_> = ids.iter().map(|&i| self.scene.thing_of(i)).collect();
        if all.len() > 1 { format!("（是 {} 样东西）", all.len()) } else { String::new() }
    }

    pub(crate) fn hide(&mut self, t: &Target) -> Result<()> {
        let (ids, partly) = self.scene.choose(t)?;
        let (lo, hi) = bounds(self.scene.parts(), &ids);
        let beside = if small(lo, hi) { self.around(&ids, lo + v3(0., 0.1, 0.), hi) } else { String::new() };
        let many = self.kinds(&ids);
        let hard = |i: &usize| {
            let d = &self.scene.draws[self.scene.parts()[*i].draw];
            d.attach == Attach::Static && d.flags & CARDS == 0
        };
        let hard: Vec<usize> = ids.iter().copied().filter(hard).collect();
        let blocked = !self.scene.footprint(&hard, self.stride(), self.pet.height, None).is_empty();
        self.remember();
        let (mut done, mut stay) = (vec![], 0);
        let s = &mut self.scene;
        let parts: Vec<Part> = ids.iter().map(|&i| s.parts()[i].clone()).collect();
        for (&i, p) in ids.iter().zip(&parts) {
            let d = &mut s.draws[p.draw];
            if d.attach == Attach::Drops {
                d.index_count = 0; // 水珠每帧另摆，不看 instances
            } else if d.single() {
                let one = s.indices.get(p.from as usize).copied().unwrap_or(0);
                s.indices[p.range()].fill(one);
            } else if p.whole(d) {
                s.instances[d.first_instance as usize + p.copy].row = [[0.; 4]; 3];
            } else {
                stay += 1;
                continue;
            }
            done.push(i);
            s.hidden.insert((p.draw, p.from, p.copy), (p.lo, p.hi));
        }
        s.changed();
        if done.is_empty() {
            return Err("这些和别的连在一起，藏不了".into());
        }
        self.edited = Rect { x0: lo.x, x1: hi.x, z0: lo.z, z1: hi.z };
        let n = |v| tidy(v, 0.005);
        print!("hide {} 藏掉 {} 件{many}，x {:.2} 到 {:.2}，z {:.2} 到 {:.2}", t.word, done.len(), n(lo.x), n(hi.x), n(lo.z), n(hi.z));
        if partly > 0 {
            print!("；{partly} 件只有一部分在圈里，没动");
        }
        if stay > 0 {
            print!("；{stay} 件藏不了");
        }
        println!();
        self.follow("hide", &done, &beside, blocked);
        Ok(())
    }

    /// 挪开这么多米，绕着自己的中心转
    pub(crate) fn shift(&mut self, t: &Target, by: V3, degrees: f32) -> Result<()> {
        let (mut ids, partly) = self.scene.choose(t)?;
        let all = ids.len();
        ids.retain(|&i| {
            let p = &self.scene.parts()[i];
            let d = &self.scene.draws[p.draw];
            d.attach == Attach::Static && (d.single() || p.whole(d))
        });
        let stay = all - ids.len();
        if ids.is_empty() {
            return Err("这些会转、会动，挪不了".into());
        }
        let (lo, hi) = bounds(self.scene.parts(), &ids);
        let beside = if small(lo, hi) { self.around(&ids, lo + v3(0., 0.1, 0.), hi) } else { String::new() };
        let many = self.kinds(&ids);
        self.remember();
        let mid = v3((lo.x + hi.x) / 2., 0., (lo.z + hi.z) / 2.);
        let to = mid + by;
        let (s, c) = (radians(degrees).sin(), radians(degrees).cos());
        let scene = &mut self.scene;
        for p in ids.iter().map(|&i| scene.parts()[i].clone()).collect::<Vec<_>>() {
            let d = scene.draws[p.draw];
            if d.single() {
                // 顶点抄一份再改，原来的不动，好还原
                let mut moved: HashMap<u32, u32> = HashMap::new();
                for k in p.range() {
                    let old = scene.indices[k];
                    scene.indices[k] = *moved.entry(old).or_insert_with(|| {
                        let mut q = scene.verts[(d.vertex_offset + old) as usize];
                        if degrees != 0. {
                            let (x, z, a, b) = (q.pos[0] - mid.x, q.pos[2] - mid.z, f32::from(q.nrm[0]), f32::from(q.nrm[2]));
                            (q.pos[0], q.pos[2]) = (to.x + c * x + s * z, to.z - s * x + c * z);
                            (q.nrm[0], q.nrm[2]) = (turned(c * a + s * b), turned(c * b - s * a));
                        } else {
                            q.pos[0] += by.x;
                            q.pos[2] += by.z;
                        }
                        q.pos[1] += by.y;
                        scene.verts.push(q);
                        scene.verts.len() as u32 - 1 - d.vertex_offset
                    });
                }
            } else {
                let m = &mut scene.instances[d.first_instance as usize + p.copy].row;
                if degrees != 0. {
                    m[0][3] -= mid.x;
                    m[2][3] -= mid.z;
                    for k in 0..4 {
                        let (a, b) = (m[0][k], m[2][k]);
                        (m[0][k], m[2][k]) = (c * a + s * b, c * b - s * a);
                    }
                    m[0][3] += mid.x;
                    m[2][3] += mid.z;
                }
                m[0][3] += by.x;
                m[1][3] += by.y;
                m[2][3] += by.z;
            }
        }
        scene.changed();
        // 按新位置放大外面的球，免得走到画面边上就不画了
        let (nlo, nhi) = bounds(scene.parts(), &ids);
        for &i in &ids {
            let (draw, lo, hi) = (scene.parts()[i].draw, scene.parts()[i].lo, scene.parts()[i].hi);
            let d = &mut scene.draws[draw];
            let far = |a: f32, b: f32, c: f32| (a - c).abs().max((b - c).abs());
            let f = v3(far(lo.x, hi.x, d.center.x), far(lo.y, hi.y, d.center.y), far(lo.z, hi.z, d.center.z));
            d.radius = d.radius.max(f.length());
        }
        let n = |v| tidy(v, 0.005);
        print!(
            "move {} 挪了 {} 件{many}，现在在 x {:.2} 到 {:.2}，y {:.2} 到 {:.2}，z {:.2} 到 {:.2}",
            t.word,
            ids.len(),
            n(nlo.x),
            n(nhi.x),
            n(nlo.y),
            n(nhi.y),
            n(nlo.z),
            n(nhi.z)
        );
        if partly > 0 {
            print!("；{partly} 件只有一部分在圈里，没动");
        }
        if stay > 0 {
            print!("；{stay} 件会转、会动的没动");
        }
        println!();
        self.edited = Rect { x0: lo.x, x1: hi.x, z0: lo.z, z1: hi.z };
        ids.iter().for_each(|&i| self.scene.pose(i, mid, by, degrees));
        self.follow("move", &ids, &beside, true);
        Ok(())
    }

    /// 放一个 glb 模型，缩放到 tall 米高
    pub(crate) fn place(&mut self, path: &str, x: f32, z: f32, tall: f32, degrees: f32) -> Result<()> {
        let mut m = load_model(path)?;
        let size = m.hi - m.lo;
        let wide = size.x.max(size.z);
        if size.y.is_nan() || size.y <= wide * 1e-4 {
            return Err(format!("模型是平的，没有高度，缩放不了：{path}"));
        }
        let k = tall / size.y;
        if tall.max(wide * k) > 500. {
            return Err(format!("缩放到 {} 米高，会有 {:.0} 米宽，太大了", Short(tall), wide * k));
        }
        self.remember();
        // 转好、缩放好，底面正中放在 x z，踩在地上
        let (s, c) = (radians(degrees).sin() * k, radians(degrees).cos() * k);
        let floor = self.scene.hit(v3(x, 1.5, z), v3(0., -1., 0.), 1e9).map_or(0., |p| p.y); // 从一米半往下找，免得落在屋顶上；下面什么都没有就算 0
        for v in &mut m.verts {
            let (a, b, p, q) = (v.pos[0], v.pos[2], f32::from(v.nrm[0]), f32::from(v.nrm[2]));
            v.pos = [c * a + s * b, (v.pos[1] - m.lo.y) * k + floor, c * b - s * a];
            (v.nrm[0], v.nrm[2]) = (turned((c * p + s * q) / k), turned((c * q - s * p) / k));
        }
        let (lo, hi) = m.indices.iter().map(|&i| V3::from(m.verts[i as usize].pos)).fold(EMPTY, |(lo, hi), p| (lo.min(p), hi.max(p)));
        let go = v3(x - (lo.x + hi.x) / 2., 0., z - (lo.z + hi.z) / 2.);
        for v in &mut m.verts {
            v.pos[0] += go.x;
            v.pos[2] += go.z;
        }
        let (lo, hi) = (lo + go, hi + go);

        let (first_tex, first_mat, first_draw) = (self.tex.len(), self.scene.materials.len(), self.scene.draws.len());
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let who = format!("place {name}");
        print!(
            "{who} 长宽高 {:.2} x {:.2} x {:.2} 米，底在 y {:.2}，{} 个三角形",
            hi.x - lo.x,
            hi.z - lo.z,
            hi.y - lo.y,
            tidy(lo.y, 0.005),
            m.indices.len() / 3
        );
        let mut cmd = self.dev.commands();
        for i in m.images {
            if let Pixels::Loaded(p) = &i.pixels {
                let t = self.upload(&mut cmd, p, false, i.repeat);
                print!("，贴图 {}（{}x{}）", self.tex.len(), i.w, i.h);
                self.tex.push(t);
                self.scene.textures.push(i);
            }
        }
        cmd.submit();
        let scene = &mut self.scene;
        scene.materials.extend(m.materials.iter().map(|q| Material { tex: q.tex.map(|t| t + first_tex), ..*q }));
        for p in &m.pieces {
            scene.origins.push(Origin { draw: scene.draws.len(), first: 0, who: who.clone(), code: String::new() });
            scene.draws.push(Draw {
                mat: first_mat + p.mat,
                attach: Attach::Static,
                flags: CAST | RECEIVE,
                first_index: scene.indices.len() as u32,
                index_count: p.count as u32,
                first_instance: 0,
                instance_count: 1,
                vertex_offset: scene.verts.len() as u32,
                center: (lo + hi) * 0.5,
                radius: (hi - lo).length() / 2.,
            });
            scene.indices.extend(&m.indices[p.first..p.first + p.count]);
        }
        scene.verts.extend(&m.verts);
        scene.changed();
        let mine: Vec<usize> = (0..scene.parts().len()).filter(|&i| scene.parts()[i].draw >= first_draw).collect();
        let (low, high) = (self.stride(), self.pet.height);
        self.scene.rewall(&[], low, high);
        let feet = self.scene.footprint(&mine, low, high, None);
        println!("{}；{}", m.note, if feet.is_empty() { "不挡路，太矮或者悬在头顶上" } else { "挡路" });
        let hits = self.around(&mine, lo + v3(0.02, 0.1, 0.02), hi - v3(0.02, 0., 0.02));
        if !hits.is_empty() {
            println!("place   碰到了：{hits}");
        }
        Ok(())
    }
}
