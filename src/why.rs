//! 一点的颜色是哪一步变的：贴图、光、影子、雾、调色。一步一步地画，每步读回来比
use crate::art::What;
use crate::gpu::Region;
use crate::pics::Area;
use crate::render::{Renderer, SHOT, To, View};
use crate::util::Short;
use nivos_core::parts::brief;
use nivos_core::*;
use std::collections::BTreeMap;

fn unhalf(h: u16) -> f32 {
    let (e, m) = (i32::from(h >> 10 & 31), f32::from(h & 1023));
    let v = if e != 0 { (1. + m / 1024.) * 2f32.powi(e - 15) } else { m / 1024. * 2f32.powi(-14) };
    if h >> 15 != 0 { -v } else { v }
}

/// 平均的颜色
#[derive(Clone, Copy, Default)]
struct Tone {
    r: f64,
    g: f64,
    b: f64,
    /// 太阳照到几成
    sun: f64,
    light: f64,
    /// 蓝比红
    tint: f64,
}
impl std::fmt::Display for Tone {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let n = |v: f64| (v + 0.5) as i32;
        write!(f, "#{:02x}{:02x}{:02x}，亮度 {:.0}，蓝比红 {:.2}", n(self.r), n(self.g), n(self.b), self.light, self.tint)
    }
}
/// 一点是什么
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// 角色和背景
    Other,
    /// 自己发光的
    Glow,
    /// 会受光的
    Lit,
}

const NAMES: [&str; 13] = [
    "",
    "贴图本来的颜色",
    "材质的颜色",
    "顶点的颜色",
    "光",
    "影子",
    "灯火和自己发的光",
    "墙角的暗边",
    "远处的雾",
    "虚化、泛光、光束",
    "调色和四角压暗",
    "前面的玻璃、水珠、飘的小片或落点",
    "旁边的玻璃、水珠带来的变化",
];

impl Renderer {
    /// 画到第 k 步，读回这一块：每个点的红绿蓝（0 到 255，屏幕上的颜色）和太阳照到几成。k 是 0 就照常画，12 是照常画、读还没做后期的那张
    fn stage(&mut self, v: &View, k: u32, r: Region) -> Vec<V4> {
        let pic = self.dev.target(self.canvas.w, self.canvas.h, SHOT);
        let mut cmd = self.dev.commands();
        self.step = if k < 12 { k } else { 0 };
        self.frame(v, &mut cmd, &pic, To::Shot, None);
        self.step = 0;
        // 前六步在场景画布上，七、八步在加了雾的那张上：都比画面大几倍，颜色也还没转成屏幕上的
        let raw = !matches!(k, 0 | 9 | 10);
        let s = if raw { self.canvas.low_w / self.canvas.w } else { 1 };
        let big = Region { x: r.x * s, y: r.y * s, w: r.w * s, h: r.h * s };
        let from = if !raw {
            &pic
        } else if k < 7 || k == 12 {
            &self.canvas.rt
        } else {
            &self.canvas.ao
        };
        let back = cmd.download(from, big, if raw { 8 } else { 4 });
        cmd.submit_wait();
        back.read(|p| {
            let at = |x: u32, y: u32, i: usize| (y as usize * big.w as usize + x as usize) * 4 + i;
            let one = |x: u32, y: u32| {
                if !raw {
                    return [0, 1, 2, 3].map(|i| f32::from(p[at(x, y, i)]));
                }
                let mut q = [0f32; 4];
                for (dy, dx) in (0..s).flat_map(|dy| (0..s).map(move |dx| (dy, dx))) {
                    for (i, q) in q.iter_mut().enumerate() {
                        let b = at(x * s + dx, y * s + dy, i) * 2;
                        *q += unhalf(u16::from_le_bytes([p[b], p[b + 1]])) / (s * s) as f32;
                    }
                }
                for q in &mut q[..3] {
                    let l = q.clamp(0., 1.);
                    *q = (if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1. / 2.4) - 0.055 }) * 255.;
                }
                q
            };
            (0..r.h).flat_map(|y| (0..r.w).map(move |x| (x, y))).map(|(x, y)| one(x, y)).map(|[x, y, z, w]| v4(x, y, z, w)).collect()
        })
    }

    /// 这一块的颜色是一步一步怎么来的；四个数里两个角一样就是一个点
    pub(crate) fn why(&mut self, v: &View, a: Area) -> Result<()> {
        let one = a.u0 == a.u1 && a.v0 == a.v1;
        let w = self.canvas.w;
        let (x, y, x1, y1) = a.dots(w, self.canvas.h);
        let r = if one { Region { x, y, w: 1, h: 1 } } else { Region { x, y, w: x1 - x, h: y1 - y } };
        // 先认出是什么：几成是场景，最多的是哪一件。后面几步只算场景的点，太阳照到几成只算会受光的
        let dots = self.ask(v);
        let s = &self.scene;
        let mut parts: BTreeMap<(usize, Option<usize>), u32> = BTreeMap::new(); // 第几块网格、第几件 → 几个点
        let mut kind = vec![];
        let mut pets = 0;
        let n = r.w * r.h;
        for d in (0..n).map(|i| &dots[((r.y + i / r.w) * w + r.x + i % r.w) as usize]) {
            kind.push(match d.what() {
                What::Nothing => Kind::Other,
                What::Pet => {
                    pets += 1;
                    Kind::Other
                }
                What::Draw(i) => {
                    *parts.entry((i, d.part(s))).or_default() += 1;
                    if s.materials[s.draws[i].mat].lit { Kind::Lit } else { Kind::Glow }
                }
            });
        }
        let scene = kind.iter().filter(|&&k| k != Kind::Other).count() as u32;
        let lit = kind.iter().filter(|&&k| k == Kind::Lit).count() as u32;
        let mean = |all: &[V4], whole: bool| {
            let mut t = Tone::default();
            for (c, &k) in all.iter().zip(&kind) {
                if whole || k != Kind::Other {
                    t.r += f64::from(c.x);
                    t.g += f64::from(c.y);
                    t.b += f64::from(c.z);
                }
                if k == Kind::Lit {
                    t.sun += f64::from(c.w);
                }
            }
            let k = f64::from(if whole { n } else { scene });
            (t.r, t.g, t.b, t.sun) = (t.r / k, t.g / k, t.b / k, t.sun / f64::from(lit.max(1)));
            t.light = t.r * 0.299 + t.g * 0.587 + t.b * 0.114;
            t.tint = t.b / t.r.max(1.);
            t
        };
        // 一样多的取前面的
        let top = parts.iter().rev().max_by_key(|(_, n)| **n).map(|(&(draw, part), &n)| {
            let who = part.map_or("来源没有记", |p| brief(&s.origins[s.parts()[p].by].who)).to_string();
            (s.materials[s.draws[draw].mat].tex, who, n)
        });
        print!("why {} {} ", Short(a.u0), Short(a.v0));
        if !one {
            print!("到 {} {} ", Short(a.u1), Short(a.v1));
        }
        let real = self.stage(v, 0, r);
        print!("最后是 {}", mean(&real, true));
        let Some((tex, who, count)) = top else {
            println!("；{}", if pets > 0 { "是角色，它有自己的画法，不走这几步" } else { "是背景，后面什么都没有" });
            return Ok(());
        };
        match tex {
            Some(t) => print!("；贴图 {t}"),
            None => print!("；没有贴图，只有颜色"),
        }
        print!("；{who}");
        if !one {
            print!("占 {:.0}%", f64::from(count) * 100. / f64::from(n));
        }
        if n > scene {
            print!("；{:.0}% 是角色和背景，下面几步不算它们", (f64::from(n - scene) * 100. / f64::from(n)).max(1.));
        }
        println!();

        let mut moves: Vec<(&str, f64, f64)> = vec![]; // 哪一步、亮了多少、蓝了多少
        let mut plain = vec![]; // 第六步的画面，和照常画的比，看前面有没有隔着东西
        let mut own = Tone::default(); // 它自己的颜色，还没照光
        let mut was: Option<Tone> = None;
        let mut facing = 1.;
        for k in if tex.is_none() && one { 2 } else { 1 }..=11u32 {
            let mut say = NAMES[k as usize];
            let all = if k == 11 { real.clone() } else { self.stage(v, k, r) };
            let now = mean(&all, false);
            if k == 11 {
                let over = self.stage(v, 12, r);
                let far = |a: &V4, b: &V4| (a.x - b.x).abs().max((a.y - b.y).abs()).max((a.z - b.z).abs()) > 2.;
                if !over.iter().zip(&plain).zip(&kind).any(|((a, b), &k)| k != Kind::Other && far(a, b)) {
                    say = NAMES[12];
                }
            }
            match k {
                0..4 => own = now,
                4 => facing = now.sun,
                6 => plain = all,
                _ => {}
            }
            let Some(before) = was else {
                println!("why   {say} {now}");
                was = Some(now);
                continue;
            };
            if (now.r - before.r).abs().max((now.g - before.g).abs()).max((now.b - before.b).abs()) < 1.5 {
                continue; // 看不出来的不说
            }
            print!("why   {}{say} → {now}", if k < 4 { "乘上" } else { "" });
            let d = now.light - before.light;
            if d.abs() >= 1. {
                print!("（{} {:.0}）", if d > 0. { "亮了" } else { "暗了" }, d.abs());
            }
            if k == 4 && lit > 0 {
                match facing {
                    f if f < 0.1 => print!("：背着太阳，只有天光"),
                    f if f > 0.9 => print!("：朝着太阳"),
                    f => print!("：{:.0}% 朝着太阳", f * 100.),
                }
            }
            if k == 5 && facing > 0. {
                print!("：{}{:.0}% 在影子里", if facing < 0.9 { "朝着太阳的面里，" } else { "" }, (100. - now.sun / facing * 100.).clamp(0., 100.));
            }
            println!();
            if k > 3 {
                moves.push((say, d, now.tint - before.tint));
            }
            was = Some(now);
        }
        // 和它自己的颜色比，最后是亮了还是暗了、偏冷还是偏暖；主要怪往同一边推得最多的那一步
        let last = mean(&real, false);
        let (light, tint) = (last.light - own.light, last.tint - own.tint);
        let most = |total: f64, least: f64, pick: fn(&(&str, f64, f64)) -> f64| {
            let same = moves.iter().rev().filter(|m| total.abs() > least && pick(m) * total > 0.);
            same.max_by(|a, b| pick(a).abs().total_cmp(&pick(b).abs())).map(|m| m.0)
        };
        let bright = most(light, 12., |m| m.1).map(|who| format!("{}，主要是{who}", if light > 0. { "亮" } else { "暗" }));
        let hue = most(tint, 0.04, |m| m.2).map(|who| format!("{}，主要是{who}", if tint > 0. { "偏冷" } else { "偏暖" }));
        let all: Vec<String> = bright.into_iter().chain(hue).collect();
        if !all.is_empty() {
            println!("why   比它自己的颜色{}", all.join("；"));
        }
        Ok(())
    }
}
