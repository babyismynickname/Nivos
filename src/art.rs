//! 美术用的：查画面上是什么、导出贴图、临时换贴图。打出结果；回错的是哪里不对
use crate::gpu::{DEPTH, Region};
use crate::pics::Area;
use crate::render::{Asked, FLOATS, NOTHING, Renderer, SHOT, To};
use crate::util::Short;
use bytemuck::{Pod, Zeroable};
use nivos_core::parts::Target;
use nivos_core::picture::Picture;
use nivos_core::*;
use std::collections::BTreeMap;

/// 画面上的一点是什么，和 pick.frag 对应
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Dot {
    /// 第几块网格，-1 是什么都没有，-2 是角色
    draw: f32,
    pub color: f32,
    pub u: f32,
    pub v: f32,
    pub at: V3,
    _w: f32,
    /// 一整张贴图盖几米
    pub mx: f32,
    pub my: f32,
    /// 这块网格的第几个三角形、第几处
    tri: f32,
    copy: f32,
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum What {
    Nothing,
    Pet,
    Draw(usize),
}
impl Dot {
    pub fn what(&self) -> What {
        match self.draw {
            d if d >= 0. => What::Draw(d as usize),
            -2. => What::Pet,
            _ => What::Nothing,
        }
    }
    /// 是 parts() 里的第几件
    pub fn part(&self, s: &Scene) -> Option<usize> {
        match self.what() {
            What::Draw(d) => s.part_at(d, self.tri as u32, self.copy as usize),
            _ => None,
        }
    }
}

/// 从多到少，一样多的按原来的顺序
pub(crate) fn most_first<K: Ord, V>(all: BTreeMap<K, V>, size: impl Fn(&V) -> f64) -> Vec<(K, V)> {
    let mut list: Vec<_> = all.into_iter().collect();
    list.sort_by(|a, b| size(&b.1).total_cmp(&size(&a.1)));
    list
}

impl Renderer {
    /// 每一点是什么，一行一行从上到下
    pub(crate) fn ask(&mut self, v: &View) -> Vec<Dot> {
        let (w, h) = (self.canvas.w, self.canvas.h);
        let to = Asked { color: [0; 3].map(|_| self.dev.target_cleared(w, h, FLOATS, NOTHING)), depth: self.dev.target(w, h, DEPTH) };
        let pic = self.dev.target(w, h, SHOT);
        let mut cmd = self.dev.commands();
        self.frame(v, &mut cmd, &pic, To::Shot, Some(&to));
        let back = to.color.each_ref().map(|t| cmd.download(t, Region { x: 0, y: 0, w, h }, 16));
        cmd.submit_wait();
        let mut dots = vec![Dot::zeroed(); w as usize * h as usize];
        for (k, b) in back.iter().enumerate() {
            b.read(|b| {
                for (dot, four) in dots.iter_mut().zip(b.chunks_exact(16)) {
                    bytemuck::bytes_of_mut(dot)[k * 16..k * 16 + 16].copy_from_slice(four);
                }
            });
        }
        dots
    }

    /// 画面上这一点是什么
    pub(crate) fn pick(&mut self, v: &View, right: f32, down: f32) -> Result<()> {
        let dots = self.ask(v);
        let (w, h) = (self.canvas.w, self.canvas.h);
        let (x, y) = (((right * w as f32) as u32).min(w - 1), ((down * h as f32) as u32).min(h - 1));
        let d = dots[(y * w + x) as usize];
        print!("pick {} {} ", Short(right), Short(down));
        let i = match d.what() {
            What::Nothing => {
                println!("什么都没有，是背景");
                return Ok(());
            }
            What::Pet => {
                println!("是角色；在 {:.2} {:.2} {:.2}", d.at.x, d.at.y, d.at.z);
                return Ok(());
            }
            What::Draw(i) => i,
        };
        let s = &self.scene;
        let mat = s.draws[i].mat;
        match s.materials[mat].tex {
            None => print!("没有贴图，只有颜色"),
            Some(t) => {
                let q = &self.tex[t];
                let on = |v: f32, n: u32| ((v - v.floor()) * n as f32) as i32;
                print!("贴图 {t}（{}x{}，这里是图上的 {} {}）", q.w, q.h, on(d.u, q.w), q.h as i32 - 1 - on(d.v, q.h));
                if d.mx > 0. && d.my > 0. {
                    print!("，一整张盖 {:.2} x {:.2} 米，每米 {:.0} x {:.0} 点", d.mx, d.my, q.w as f32 / d.mx, q.h as f32 / d.my);
                }
                print!("，{} 块网格在用", s.draws.iter().filter(|e| s.materials[e.mat].tex == Some(t)).count());
            }
        }
        println!("；底色 #{:06x}；材质 {mat}；在 {:.2} {:.2} {:.2}", d.color as u32, d.at.x, d.at.y, d.at.z);
        let o = s.origin_of(i, d.tri as u32).map(|o| &s.origins[o]);
        println!("pick   来源：{}", o.map_or(if s.origins_why.is_empty() { "没有记" } else { &s.origins_why }, |o| &o.who));
        if let Some(o) = o.filter(|o| !o.code.is_empty()) {
            println!("pick   代码：{}", o.code);
        }
        Ok(())
    }

    /// 这一块里都有哪些贴图，各占多少
    pub(crate) fn pick_area(&mut self, v: &View, a: Area) -> Result<()> {
        let dots = self.ask(v);
        let (w, h) = (self.canvas.w, self.canvas.h);
        let (x0, y0, x1, y1) = a.dots(w, h);
        // 贴图几号，-1 只有颜色，-2 角色，-3 背景 → 几个点
        let mut count: BTreeMap<i32, u32> = BTreeMap::new();
        for y in y0..y1 {
            for d in &dots[(y * w + x0) as usize..(y * w + x1) as usize] {
                let k = match d.what() {
                    What::Nothing => -3,
                    What::Pet => -2,
                    What::Draw(i) => self.scene.materials[self.scene.draws[i].mat].tex.map_or(-1, |t| t as i32),
                };
                *count.entry(k).or_default() += 1;
            }
        }
        let mut list: Vec<(u32, i32)> = count.into_iter().map(|(t, n)| (n, t)).collect();
        list.sort_by(|a, b| b.cmp(a));
        println!("pick {} {} 到 {} {} 有 {} 种", Short(a.u0), Short(a.v0), Short(a.u1), Short(a.v1), list.len());
        const MOST: usize = 12;
        for &(n, t) in list.iter().take(MOST) {
            print!("pick   {:.1}% ", f64::from(n) * 100. / f64::from((x1 - x0) * (y1 - y0)));
            match t {
                -1 => println!("没有贴图，只有颜色"),
                -2 => println!("角色"),
                -3 => println!("背景"),
                _ => println!("贴图 {t}（{}x{}）", self.tex[t as usize].w, self.tex[t as usize].h),
            }
        }
        if list.len() > MOST {
            println!("pick   还有 {} 种更少的没列", list.len() - MOST);
        }
        Ok(())
    }

    /// 来源里有这几个字的东西都在哪
    pub(crate) fn find(&self, t: &Target) -> Result<()> {
        let s = &self.scene;
        let (ids, partly) = s.choose(t)?;
        // 离得近的并成一处：在哪、几件、谁做的
        let mut spots: Vec<(V3, u32, usize)> = vec![];
        for p in ids.iter().map(|&i| &s.parts()[i]) {
            let at = p.mid();
            match spots.iter_mut().find(|q| (q.0.x - at.x).hypot(q.0.z - at.z) < 4.) {
                Some(q) => q.1 += 1,
                None => spots.push((at, 1, p.by)),
            }
        }
        spots.sort_by_key(|s| std::cmp::Reverse(s.1));
        print!("find {} 有 {} 件，分在 {} 处（4 米内算一处）", t.word, ids.len(), spots.len());
        if partly > 0 {
            print!("；还有 {partly} 件只有一部分在圈里");
        }
        println!();
        const MOST: usize = 10;
        for (at, n, by) in spots.iter().take(MOST) {
            println!("find   {:.2} {:.2} {:.2} 一带 {n} 件：{}", at.x, at.y, at.z, s.origins[*by].who);
        }
        if spots.len() > MOST {
            println!("find   还有 {} 处没列", spots.len() - MOST);
        }
        Ok(())
    }

    pub(crate) fn known(&self, i: i64) -> Result<usize> {
        usize::try_from(i).ok().filter(|&i| i < self.tex.len()).ok_or_else(|| format!("没有这张贴图，编号是 0 到 {}", self.tex.len() - 1))
    }
    /// 场景包里的图是从最下面一行开始存的，存出来、换进去都翻一下，人看着是正的
    pub(crate) fn save_texture(&self, i: i64, path: &str) -> Result<()> {
        let i = self.known(i)?;
        let saved = self.scene.picture(i).is_some_and(|mut p| {
            p.flip();
            p.save(path)
        });
        if !saved {
            return Err(format!("贴图存不了：{path}"));
        }
        let t = &self.scene.textures[i];
        let (repeat, nearest) = (if t.repeat { "可以平铺" } else { "只铺一张" }, if t.nearest { "没有缩小版" } else { "有缩小版" });
        println!("tex {i} {}x{}，{repeat}，{nearest} -> {path}", t.w, t.h);
        Ok(())
    }
    /// 换成别的图，kx、ky：横着竖着各多铺几遍
    pub(crate) fn swap_texture(&mut self, i: i64, path: &str, kx: f32, ky: f32) -> Result<()> {
        let i = self.known(i)?;
        if kx <= 0. || ky <= 0. {
            return Err("横竖铺几遍要大于 0".into());
        }
        let mut p = Picture::load(path).ok_or_else(|| format!("图读不出来，要 png：{path}"))?;
        if p.w().max(p.h()) > 16384 {
            return Err(format!("图太大，长宽最多 16384 个点：{path}"));
        }
        p.flip();
        let p = std::sync::Arc::new(p); // 留着，种草和算反弹光要查颜色
        let (nearest, repeat) = (self.scene.textures[i].nearest, self.scene.textures[i].repeat);
        let mut cmd = self.dev.commands();
        let tiled = kx != 1. || ky != 1.; // 要平铺就得用能重复的取样器
        let t = self.upload(&mut cmd, &p, nearest && !tiled, repeat || tiled);
        cmd.submit();
        self.tex[i] = crate::render::Tex { kx, ky, pic: Some(p.clone()), ..t };
        println!("tex {i} 换成 {path}（{}x{}），横铺 {} 遍，竖铺 {} 遍", p.w(), p.h(), Short(kx), Short(ky));
        Ok(())
    }
}
