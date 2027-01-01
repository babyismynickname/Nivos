//! 自检脚本：一行一条命令，# 开头是注释。有一条不对就返回 1，并打一行 FAIL。命令的写法在 说明.md 里
use crate::bake::tell_real;
use crate::pics::{self, Area};
use crate::render::{Renderer, SHOT, To};
use crate::run::Args;
use crate::util::{Short, fail, set_row};
use nivos_core::nav::{Nav, Spot, Stand};
use nivos_core::parts::{Target, brief};
use nivos_core::*;
use std::collections::BTreeSet;
use std::f32::consts::PI;
use std::fs;
use std::time::Instant;

/// near 的回答：先说能不能走，再从近到远列障碍
fn tell_near(nav: &Nav, me: V3, x: f32, z: f32, reach: f32) {
    const DIR: [&str; 8] = ["东", "东南", "南", "西南", "西", "西北", "北", "东北"];
    let n = nav.look(x, z, reach, me);
    let why = match n.why {
        Stand::Open => "能走",
        Stand::CutOff => "能走，但从角色这里过不去",
        Stand::Inside => "不能走，在障碍里",
        Stand::TooClose => "不能走，紧挨着障碍",
        Stand::Outside => "不能走，在能走的范围外面",
    };
    print!("near {} {} {why}", Short(x), Short(z));
    match n.spot {
        None => print!("；整个场景都没有能走的地方"),
        Some(p) if n.why != Stand::Open => print!("；最近走得到的是 {:.2} {:.2}，差 {:.1} 米", p.x, p.z, (p.x - x).hypot(p.z - z)),
        _ => {}
    }
    println!("；{} 米内有 {} 个障碍", Short(reach), n.blocks.len());
    const MOST: usize = 8;
    for b in n.blocks.iter().take(MOST) {
        if b.dist > 0. {
            let k = (b.to.z.atan2(b.to.x) / (PI / 4.)).round() as i32 & 7;
            print!("near   {} {:.1} 米：", DIR[k as usize], b.dist);
        } else {
            print!("near   就在里面：");
        }
        let r = b.bounds;
        if b.round {
            println!("圆 中心 {:.2} {:.2} 半径 {:.2}", (r.x0 + r.x1) / 2., (r.z0 + r.z1) / 2., (r.x1 - r.x0) / 2.);
        } else {
            println!("方 x {:.2} 到 {:.2}，z {:.2} 到 {:.2}", r.x0, r.x1, r.z0, r.z1);
        }
    }
    if n.blocks.len() > MOST {
        println!("near   还有 {} 个更远的没列", n.blocks.len() - MOST);
    }
}

/// scan 要怎么说
enum Tell<'a> {
    /// 每种最多列几处
    List(usize),
    /// 留成单子
    Keep(&'a str),
    /// 只说和上次留的单子比，多了哪些、少了几处
    Diff(&'a str),
}
fn tell_scan(scene: &Scene, nav: &Nav, me: V3, tall: f32, tell: Tell) -> Result<()> {
    const WHAT: [&str; 3] = ["看着挡路，其实能穿过去", "走不进去，可是什么都看不见", "能走，可是从角色这里过不去"];
    let s = nav.scan(scene, me, tall);
    let all = [&s.through, &s.bare, &s.cut];
    let line = |p: &Spot| {
        let who = p.from.map_or(String::new(), |o| format!("：{}", scene.origins[o].who));
        println!("scan   {:.2} {:.2} 一带 {:.2} 平方米{who}", p.at.x, p.at.z, p.size);
    };
    match tell {
        Tell::Keep(file) => {
            let text: String = (0..3).flat_map(|k| all[k].iter().map(move |p| format!("{k} {:.2} {:.2}\n", p.at.x, p.at.z))).collect();
            fs::write(file, text).map_err(|_| format!("单子存不了：{file}"))?;
            println!("keep scan（{}、{}、{} 处）", all[0].len(), all[1].len(), all[2].len());
        }
        Tell::Diff(file) => {
            let text = fs::read_to_string(file).map_err(|_| "没有留过单子，改之前先带 keep 跑一次")?;
            // 哪一种、在哪、这次还在不在
            let mut old: Vec<([f32; 3], bool)> = text
                .lines()
                .filter_map(|l| {
                    let n: Vec<f32> = l.split_whitespace().map_while(|w| w.parse().ok()).collect();
                    Some((n.try_into().ok()?, false))
                })
                .collect();
            let mut fresh = 0;
            for (k, spots) in all.iter().enumerate() {
                for p in spots.iter() {
                    if let Some(o) = old.iter_mut().rev().find(|(o, _)| o[0] == k as f32 && (o[1] - p.at.x).hypot(o[2] - p.at.z) < 0.5) {
                        o.1 = true;
                        continue;
                    }
                    if fresh == 0 {
                        println!("scan 比上次多出来的：");
                    }
                    fresh += 1;
                    println!("scan  {}", WHAT[k]);
                    line(p);
                }
            }
            let gone = old.iter().filter(|o| !o.1).count();
            if fresh > 0 || gone > 0 {
                println!("scan 和上次比，多了 {fresh} 处，少了 {gone} 处");
            } else {
                println!("scan 和上次一样");
            }
        }
        Tell::List(most) => {
            for (what, spots) in WHAT.iter().zip(all) {
                println!("scan {what}：{} 处", spots.len());
                spots.iter().take(most).for_each(line);
                if spots.len() > most {
                    println!("scan   还有 {} 处更小的没列，要看就写 scan {}", spots.len() - most, spots.len());
                }
            }
        }
    }
    Ok(())
}

/// 藏掉、挪开的东西那里，有没有游戏自己加的圆障碍：那是写在代码里的，不会跟着动
fn tell_round(cmd: &str, g: &dyn App, r: Rect) {
    let Some(nav) = g.ground() else { return };
    for o in nav.circles.iter().filter(|o| r.has(o.x, o.z)) {
        println!("{cmd}   游戏另外加的圆障碍没动：中心 {:.2} {:.2} 半径 {:.2}", o.x, o.z, o.r);
    }
}

fn stand(g: &mut dyn App, scene: &mut Scene, p: V3, t: f64) {
    g.place(p.x, p.z);
    g.step(scene, t, 0., true);
}

/// 走到看得见它的地方，截一张只有它的特写。角色留在那里，后面的 pick、list 用的还是整个画面
fn see(g: &mut dyn App, r: &mut Renderer, t: f64, dir: &str, name: &str, what: &Target) -> Result<()> {
    let s = &r.scene;
    let (ids, _) = s.choose(what)?;
    let all = s.parts().to_vec();
    let clear = |i: usize| {
        let d = &s.draws[all[i].draw];
        d.attach == Attach::Drops || s.materials[d.mat].transparent
    };
    if ids.iter().all(|&i| clear(i)) {
        return Err("这是半透明的东西或者水珠，see、list、pick 都不算它，用 shot 看".into());
    }
    // 离得近的并成一处，从件数多的看起
    let mut spots: Vec<Vec<usize>> = vec![];
    for i in ids {
        let near = |q: &&mut Vec<usize>| {
            let d = all[q[0]].mid() - all[i].mid();
            what.ring.is_some() || d.x.hypot(d.z) < 4.
        };
        match spots.iter_mut().find(near) {
            Some(q) => q.push(i),
            None => spots.push(vec![i]),
        }
    }
    spots.sort_by_key(|q| std::cmp::Reverse(q.len()));

    /// 找到的最好的一处
    struct Best {
        score: f32,
        seen: crate::edit::Seen,
        stand: V3,
        mid: V3,
        spot: usize,
    }
    let (w, h) = (r.canvas.w, r.canvas.h);
    let sh = 180;
    let sw = (sh * w / h).max(16); // 找的时候用小图，数看得见几个点
    let home = g.at();
    let mut best: Option<Best> = None;
    let mut tries = 0;
    r.resize(sw, sh);
    // 出了画面的
    let out = |b: &Area| b.u0 <= 0. || b.v0 <= 0. || b.u1 >= 1. || b.v1 >= 1.;
    while tries < spots.len().min(6) {
        // 占不到 1%、或者被画面边切掉的不算好，接着看后面几处，最后用最好的
        if best.as_ref().is_some_and(|b| b.seen.dots * 100 > sw * sh && !out(&b.seen.bounds)) {
            break;
        }
        let want = &spots[tries];
        let skin = r.spread(want);
        let (lo, hi) = want.iter().fold(EMPTY, |(lo, hi), &i| (lo.min(all[i].lo), hi.max(all[i].hi)));
        let mid = v3((lo.x + hi.x) / 2., 0., (lo.z + hi.z) / 2.);
        let side = v3(home.x.clamp(lo.x, hi.x), 0., home.z.clamp(lo.z, hi.z));
        let had = best.as_ref().map_or(0., |b| b.score);
        let mut tried: Vec<V3> = vec![];
        let mut look = |best: &mut Option<Best>, mut p: V3| {
            if let Some(nav) = g.ground() {
                match nav.look(p.x, p.z, 0., home).spot {
                    Some(q) if (q.x - p.x).hypot(q.z - p.z) <= 3. => p = q,
                    _ => return,
                }
            }
            if tried.iter().any(|q| (q.x - p.x).hypot(q.z - p.z) < 0.5) {
                return;
            }
            tried.push(p);
            stand(g, &mut r.scene, p, t);
            let Some(seen) = r.seen(&g.view(), want, &skin) else { return };
            // 点越多越好；出了画面的、偏在边上的、被挡着的往后排
            let b = &seen.bounds;
            let off = ((b.u0 + b.u1) / 2. - 0.5).hypot((b.v0 + b.v1) / 2. - 0.5);
            let score = seen.dots as f32 * (1. - off) * (if out(b) { 0.3 } else { 1. }) * (1. - 0.9 * seen.hidden);
            if score > best.as_ref().map_or(0., |b| b.score) {
                *best = Some(Best { score, seen, stand: p, mid, spot: tries });
            }
        };
        // 先每隔三米站一下，再在最好的那处旁边细找；都看不见就换密一点再找一遍
        let grid = |c: V3, step: f32, xs: std::ops::RangeInclusive<i32>, zs: std::ops::RangeInclusive<i32>| -> Vec<V3> {
            zs.flat_map(|j| xs.clone().map(move |i| v3(c.x + i as f32 * step, 0., c.z + j as f32 * step))).collect()
        };
        grid(mid, 3., -2..=2, -2..=4).into_iter().for_each(|p| look(&mut best, p));
        if (hi.x - lo.x).max(hi.z - lo.z) > 12. {
            grid(side, 3., -2..=2, -2..=4).into_iter().for_each(|p| look(&mut best, p)); // 很大的，也在离角色最近的那一边找
        }
        if (home.x - mid.x).hypot(home.z - mid.z) < 20. {
            look(&mut best, home);
        }
        if best.is_none() {
            grid(mid, 1.5, -5..=5, -5..=9).into_iter().for_each(|p| look(&mut best, p));
        }
        if let Some(c) = best.as_ref().filter(|b| b.score > had).map(|b| b.stand) {
            grid(c, 1., -1..=1, -1..=1).into_iter().for_each(|p| look(&mut best, p));
        }
        tries += 1;
    }
    r.resize(w, h);
    let Some(best) = best else {
        stand(g, &mut r.scene, home, t);
        let why = "站在附近走得到的地方都看不见它，不是被挡着就是太小";
        return Err(if spots.len() == 1 {
            why.into()
        } else {
            format!("{why}。一共 {} 处，试了件数最多的 {tries} 处，看别处在后面加 @ x z 米", spots.len())
        });
    };
    stand(g, &mut r.scene, best.stand, t);
    // 四边留一点，裁下来长的一边 480 个点左右；画得不比游戏里细
    let b = best.seen.bounds;
    let (mu, mv) = ((b.u1 - b.u0) * 0.1 + 0.01, (b.v1 - b.v0) * 0.1 + 0.01);
    let cut = Area { u0: (b.u0 - mu).max(0.), v0: (b.v0 - mv).max(0.), u1: (b.u1 + mu).min(1.), v1: (b.v1 + mv).min(1.) };
    let shape = w as f32 / h as f32;
    let fine = ((480. / ((cut.u1 - cut.u0) * shape).max(cut.v1 - cut.v0)) as u32).clamp(270, 1080);
    let big = fine.min(((8000. / shape) as u32).max(16));
    r.resize(((big as f32 * shape + 0.5) as u32).max(16), big);
    r.shot(&g.view(), &pics::path(dir, name), None);
    r.resize(w, h);
    let (w2, h2) = pics::crop(dir, name, cut)?;
    let s = &r.scene;
    print!("see {name} {} 在 {:.2} {:.2} 一带", brief(&s.origins[all[spots[best.spot][0]].by].who), best.mid.x, best.mid.z);
    if spots.len() > 1 {
        print!("（一共 {} 处，这是第 {} 处；看别处在后面加 @ x z 米）", spots.len(), best.spot + 1);
    }
    println!(
        "；角色站在 {:.2} {:.2}；画面上 右 {:.2} 到 {:.2} 下 {:.2} 到 {:.2}，占 {:.1}%；图 {w2}x{h2}",
        best.stand.x,
        best.stand.z,
        b.u0,
        b.u1,
        b.v0,
        b.v1,
        best.seen.dots as f32 * 100. / (sw * sh) as f32
    );
    if best.seen.hidden > 0.03 {
        println!("see   被挡住 {:.0}%，主要是 {}", best.seen.hidden * 100., best.seen.who);
    }
    Ok(())
}

/// 每隔八米站一下，把走得到的地方的画面都收来。让替身去走，现在的画面不变
fn everywhere(me: &mut dyn App, scene: &mut Scene, t: f64) -> Vec<View> {
    let mut twin = me.copy();
    let own = twin.is_none();
    let now = me.view();
    let g: &mut dyn App = twin.as_deref_mut().unwrap_or(me);
    let home = g.at();
    let mut all = vec![];
    let mut within = Rect::EMPTY;
    scene.walk.iter().for_each(|q| within.grow(*q));
    let mut tried: Vec<V3> = vec![];
    let mut z = within.z0 + 2.;
    while z < within.z1 {
        let mut x = within.x0 + 2.;
        while x < within.x1 {
            let spot = g.ground().and_then(|nav| nav.look(x, z, 0., home).spot);
            if let Some(p) = spot.filter(|p| (p.x - x).hypot(p.z - z) <= 4. && !tried.iter().any(|q| (q.x - p.x).hypot(q.z - p.z) < 4.)) {
                tried.push(p);
                stand(g, scene, p, t);
                all.push(g.view());
            }
            x += 8.;
        }
        z += 8.;
    }
    if own {
        stand(g, scene, home, t);
    }
    if all.is_empty() {
        all.push(now);
    }
    all
}

/// 一行里剩下的词
struct Words<'a>(&'a str);
impl<'a> Words<'a> {
    fn next(&mut self) -> Option<&'a str> {
        let s = self.0.trim_start();
        let (word, rest) = s.split_at(s.find(char::is_whitespace).unwrap_or(s.len()));
        self.0 = rest;
        (!word.is_empty()).then_some(word)
    }
    fn name(&mut self) -> &'a str {
        self.next().unwrap_or("")
    }
    /// 剩下的都读成数；有一个不是数就回空的
    fn numbers(&mut self) -> Option<Vec<f32>> {
        std::iter::from_fn(|| self.next()).map(number).collect()
    }
    /// 剩下的读成数，个数要在 least 到 most 之间
    fn count(&mut self, least: usize, most: usize) -> Option<Vec<f32>> {
        self.numbers().filter(|n| (least..=most).contains(&n.len()))
    }
    /// 剩下的读成「东西」
    fn target(&mut self, cmd: &str) -> Result<Target> {
        let mut t = Target { word: self.0.trim().into(), ring: None };
        // 文件名里的 @ 不算
        if let Some(at) = t.word.rfind('@').filter(|&at| at == 0 || t.word.as_bytes()[at - 1] == b' ') {
            let n = Words(&t.word[at + 1..]).count(3, 3).filter(|n| n[2] > 0.).ok_or("@ 后面要写 x z 米")?;
            t.ring = Some((n[0], n[1], n[2]));
            t.word = t.word[..at].trim_end().into();
        }
        if t.word.is_empty() {
            return Err(format!("{cmd} 要写是哪样东西"));
        }
        if t.word == "*" && t.ring.is_none() {
            return Err("* 后面要写 @ x z 米".into());
        }
        Ok(t)
    }
}
fn number(w: &str) -> Option<f32> {
    w.parse().ok().filter(|v: &f32| v.is_finite())
}

const WHERE: &str = "位置写占画面的几成，0 到 1；一块要写左上角和右下角四个数";
fn area(n: &[f32]) -> Result<Area> {
    match *n {
        [u0, v0, u1, v1] if u0 >= 0. && v0 >= 0. && u1 <= 1. && v1 <= 1. && u0 < u1 && v0 < v1 => Ok(Area { u0, v0, u1, v1 }),
        _ => Err(WHERE.into()),
    }
}
/// 两个数是一个点
fn point(n: &[f32]) -> Option<(f32, f32)> {
    match *n {
        [u, v] if (0. ..=1.).contains(&u) && (0. ..=1.).contains(&v) => Some((u, v)),
        _ => None,
    }
}

/// 跑一份脚本时记着的
struct Script<'a> {
    g: &'a mut dyn App,
    r: &'a mut Renderer,
    out: &'a str,
    keep: bool,
    /// 开着显卡检查，慢是应该的
    gpu: bool,
    t: f64,
    /// 这次截过的图：keep 和 diff 只认这些，免得拿到上次剩下的
    taken: BTreeSet<String>,
}
impl Script<'_> {
    fn picture(&mut self, name: &str, raw: bool) {
        let raw = raw.then(|| format!("{}/{name}", self.out));
        self.r.shot(&self.g.view(), &pics::path(self.out, name), raw.as_deref());
        self.taken.insert(name.into());
    }
    fn took(&self, name: &str) -> Result<()> {
        if self.taken.contains(name) { Ok(()) } else { Err(format!("这份脚本前面还没截过 {name}")) }
    }
    fn keep_folder(&self) -> Result<String> {
        let dir = format!("{}/keep", self.out);
        fs::create_dir_all(&dir).map_err(|_| format!("建不了文件夹：{dir}"))?;
        Ok(dir)
    }
    fn ground(&self) -> Result<&Nav> {
        self.g.ground().ok_or_else(|| "游戏没有交出寻路（App::ground），查不了".into())
    }
    /// 走这么多秒，或者走到为止。回走了几帧、有几帧在墙里
    fn walk(&mut self, seconds: f32, stop: bool) -> (u32, u32) {
        let (mut u, mut k, mut wall) = (self.t, 0, 0);
        while (k as f32) < seconds * 60. && (!stop || self.g.moving()) {
            u += 1. / 60.;
            self.g.step(&mut self.r.scene, u, 1. / 60., false);
            wall += u32::from(self.g.in_solid());
            k += 1;
        }
        (k, wall)
    }

    fn go(&mut self, c: &str, n: &[f32]) -> Result<()> {
        let begin = Instant::now();
        if c == "go" {
            self.g.go_to(n[0], n[1]);
        } else {
            let aspect = self.r.canvas.w as f32 / self.r.canvas.h as f32;
            self.g.click(&self.r.scene, n[0], n[1], aspect);
        }
        let think = begin.elapsed().as_secs_f64() * 1e3;
        let (k, wall) = self.walk(n[2], true);
        let p = self.g.at();
        println!("{c} {} {} -> {:.2} {:.2} {:.1}s solid={wall} think={think:.1}ms", Short(n[0]), Short(n[1]), p.x, p.z, f64::from(k) / 60.);
        if wall > 0 {
            return Err(format!("路上穿墙了，停在 {:.2} {:.2}", p.x, p.z));
        }
        match n[3..] {
            [x, z] if (p.x - x).hypot(p.z - z) > 0.05 => Err(format!("应该走到 {x:.2} {z:.2}，实际停在 {:.2} {:.2}", p.x, p.z)),
            _ => Ok(()),
        }
    }

    /// 边走边画，等显卡画完再画下一张，量的是整张画面的时间
    fn bench(&mut self, many: usize, most: f32) -> Result<()> {
        let (w, h) = (self.r.canvas.w, self.r.canvas.h);
        let pic = self.r.dev.target(w, h, SHOT);
        let (mut ms, mut cpu) = (vec![], 0.);
        for i in 0..many {
            let a = Instant::now();
            self.t += 1. / 60.;
            if i % 60 == 0 {
                let at = self.g.at();
                self.g.go_to(at.x + if i / 60 % 2 == 1 { 4. } else { -4. }, at.z);
            }
            self.g.step(&mut self.r.scene, self.t, 1. / 60., false);
            let mut cmd = self.r.dev.commands();
            self.r.frame(&self.g.view(), &mut cmd, &pic, To::Shot, None);
            cmd.submit_then(|| cpu += a.elapsed().as_secs_f64() * 1e3);
            ms.push(a.elapsed().as_secs_f64() * 1e3);
        }
        ms.sort_by(f64::total_cmp);
        let mid = ms[many / 2];
        println!("bench {w}x{h} n={many} median={mid:.2}ms p99={:.2}ms cpu={:.2}ms draws={}", ms[many * 99 / 100], cpu / many as f64, self.r.stats.draws);
        if most > 0. && !self.gpu && mid > f64::from(most) { Err(format!("画一张要 {mid:.2} 毫秒，超过了 {most:.2}")) } else { Ok(()) }
    }

    fn look(&mut self, s: &mut Words) -> Result<()> {
        const NAMES: [&str; 4] = ["sun", "sky", "ground", "fill"];
        let l = &mut self.r.look;
        let all = [&mut l.sun, &mut l.sky, &mut l.ground, &mut l.fill];
        if let Some(name) = s.next() {
            let i = NAMES.iter().position(|&n| n == name).ok_or_else(|| format!("光只有 sun、sky、ground、fill 四种，没有 {name}"))?;
            let color = s.name();
            let color = Some(color).filter(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit())).and_then(|c| u32::from_str_radix(c, 16).ok());
            let color = color.ok_or("颜色要写六位，像 ffe6c8")?;
            let n = s.count(0, 1).filter(|n| n.iter().all(|&p| p >= 0.)).ok_or("强弱要写一个不小于 0 的数")?;
            all[i].color = color;
            all[i].power = n.first().copied().unwrap_or(all[i].power);
        }
        let list: String = NAMES.iter().zip(all).map(|(n, l)| format!(" {n} {:06x} {}", l.color, Short(l.power))).collect();
        println!("look{list}");
        Ok(())
    }

    fn run(&mut self, line: &str) -> Result<()> {
        let mut words = Words(line);
        let s = &mut words;
        let c = s.name();
        // 这几条要用寻路，前面 hide、move 过就要重算
        if matches!(c, "go" | "click" | "walkshot" | "bench" | "near" | "scan" | "see" | "sharp") {
            self.g.sync(&self.r.scene);
        }
        match c {
            "size" => {
                let fits = |n: &Vec<f32>| {
                    let (a, b) = (n[0].min(n[1]), n[0].max(n[1]));
                    a >= 16. && b <= 8192. && b <= 16. * a
                };
                let n = s.count(2, 2).filter(fits).ok_or("size 后面写宽和高，16 到 8192，长的不超过短的 16 倍")?;
                self.r.resize(n[0] as u32, n[1] as u32);
            }
            "at" => {
                let n = s.count(2, 2).ok_or("at 后面写 x z")?;
                stand(self.g, &mut self.r.scene, v3(n[0], 0., n[1]), self.t);
            }
            "shot" => {
                const HOW: &str = "shot 后面写名字、时间、x z";
                let name = s.name();
                self.t = 2.;
                self.t = s.next().and_then(|w| w.parse().ok()).filter(|t: &f64| t.is_finite()).ok_or(HOW)?;
                let (x, z) = (s.next().and_then(number).ok_or(HOW)?, s.next().and_then(number).ok_or(HOW)?);
                stand(self.g, &mut self.r.scene, v3(x, 0., z), self.t);
                self.picture(name, s.next().is_some());
                let (v, c, n) = (self.g.view(), &self.r.canvas, &self.r.stats);
                println!("shot {name} {} {} wide={:.4} cut={:.3} draws={} shadow={}", c.low_w, c.low_h, v.wide, v.cut, n.draws, n.shadow_draws);
            }
            "go" | "click" => {
                let first = if c == "go" { " x z" } else { "右 下" };
                let n = s.count(3, 5).filter(|n| n.len() != 4).ok_or_else(|| format!("{c} 后面写{first} 秒，再加应该停在哪的 x z 也行"))?;
                self.go(c, &n)?;
            }
            "walkshot" => {
                let name = s.name();
                let n = s.count(3, 3).ok_or("walkshot 后面写名字、x z、秒")?;
                self.g.go_to(n[0], n[1]);
                self.walk(n[2], false);
                self.picture(name, false);
                println!("walkshot {name} -> {:.2} {:.2}", self.g.at().x, self.g.at().z);
            }
            "turn" => {
                let name = s.name();
                let n = s.count(1, 1).ok_or("turn 后面写名字、角度")?;
                self.g.face(radians(n[0]));
                self.picture(name, false);
            }
            "near" => {
                let n = s.count(2, 3).ok_or("near 后面要写 x z，再加几米也行")?;
                tell_near(self.ground()?, self.g.at(), n[0], n[1], n.get(2).copied().unwrap_or(6.));
            }
            "scan" => {
                let file = format!("{}/keep/scan.txt", self.out);
                let tell = match s.0.trim() {
                    "diff" if self.keep => Tell::Keep(&file),
                    "diff" => Tell::Diff(&file),
                    _ => {
                        let n = s.count(0, 1).filter(|n| n.iter().all(|&n| n >= 1.)).ok_or("scan 后面只能写最多列几处，或者写 diff")?;
                        Tell::List(n.first().map_or(12, |&n| n as usize))
                    }
                };
                let nav = self.ground()?;
                if let Tell::Keep(_) = tell {
                    self.keep_folder()?;
                }
                tell_scan(&self.r.scene, nav, self.g.at(), self.r.pet.height, tell)?;
            }
            "keep" | "diff" => {
                let name = s.name();
                let how = if c == "diff" { "diff 名字后面只能再写一个百分比" } else { "keep 后面只写名字" };
                let n = s.count(0, usize::from(c == "diff")).ok_or(how)?;
                self.took(name)?;
                if c == "diff" && !self.keep {
                    return pics::compare(self.out, name, n.first().copied());
                }
                let to = self.keep_folder()?;
                fs::copy(pics::path(self.out, name), pics::path(&to, name)).map_err(|_| format!("底图存不了：{name}"))?;
                println!("keep {name}");
            }
            "bench" => {
                let n = s.count(1, 2).filter(|n| (1. ..=1e5).contains(&n[0])).ok_or("bench 后面写画几张，再加最多几毫秒也行")?;
                self.bench(n[0] as usize, n.get(1).copied().unwrap_or(0.))?;
            }
            "pick" => {
                let n = s.numbers().ok_or(WHERE)?;
                match point(&n) {
                    Some((u, v)) => self.r.pick(&self.g.view(), u, v)?,
                    None => self.r.pick_area(&self.g.view(), area(&n)?)?,
                }
            }
            "list" => {
                let n = s.numbers().ok_or(WHERE)?;
                self.r.list(&self.g.view(), if n.is_empty() { Area::ALL } else { area(&n)? })?;
            }
            "sharp" => {
                let n = s.count(0, 1).filter(|n| n.iter().all(|&n| n >= 1.)).ok_or("sharp 后面只能写每种最多列几行")?;
                let views = everywhere(self.g, &mut self.r.scene, self.t);
                self.r.sharp(&views, n.first().map_or(6, |&n| n as usize))?;
            }
            "uses" => {
                let what = s.target(c)?;
                match what.word.parse::<i64>() {
                    Ok(_) if what.ring.is_some() => return Err("贴图编号后面不能加圈".into()),
                    Ok(i) => self.r.uses(i)?,
                    Err(_) => self.r.uses_by(&what)?,
                }
            }
            "why" => {
                let n = s.numbers().ok_or(WHERE)?;
                let a = match point(&n) {
                    Some((u, v)) => Area { u0: u, v0: v, u1: u, v1: v },
                    None => area(&n)?,
                };
                self.r.why(&self.g.view(), a)?;
            }
            "find" => self.r.find(&s.target(c)?)?,
            "hide" => {
                self.r.hide(&s.target(c)?)?;
                tell_round(c, self.g, self.r.edited);
            }
            "see" => {
                let name = s.name();
                see(self.g, self.r, self.t, self.out, name, &s.target(c)?)?;
                self.taken.insert(name.into());
            }
            "move" => {
                let mut by = [0.; 4];
                for v in &mut by {
                    *v = s.next().and_then(number).ok_or("move 后面先写四个数：往东、往上、往南几米，转几度；再写是哪样东西")?;
                }
                self.r.shift(&s.target(c)?, v3(by[0], by[1], by[2]), by[3])?;
                tell_round(c, self.g, self.r.edited);
            }
            "place" => {
                let file = s.name();
                let n = s.count(3, 4).filter(|n| n[2] > 0.).ok_or("place 后面写模型文件、x z、高几米，再加转几度也行")?;
                self.r.place(file, n[0], n[1], n[2], n.get(3).copied().unwrap_or(0.))?;
            }
            "undo" => {
                s.count(0, 0).ok_or("undo 后面不用写别的")?;
                self.r.undo();
            }
            "color" => {
                let name = s.name();
                self.took(name)?;
                let n = s.numbers().ok_or(WHERE)?;
                pics::color(self.out, name, if n.is_empty() { Area::ALL } else { area(&n)? })?;
            }
            "tex" => {
                let i: i64 = s.next().and_then(|w| w.parse().ok()).ok_or("tex 后面要写贴图编号，用 pick 查")?;
                let Some(file) = s.next() else {
                    let dump = format!("tex{i}");
                    if self.taken.contains(&dump) {
                        return Err(format!("{dump} 已经是截图的名字，截图换个名字"));
                    }
                    return self.r.save_texture(i, &pics::path(self.out, &dump));
                };
                let n = s.numbers().filter(|n| n.is_empty() || n.len() == 2).ok_or("横竖铺几遍要写两个数")?;
                self.r.swap_texture(i, file, n.first().copied().unwrap_or(1.), n.last().copied().unwrap_or(1.))?;
            }
            "look" => self.look(s)?,
            "real" => {
                let n = s.count(0, 5).filter(|n| n.iter().all(|&v| v >= 0.)).ok_or("real 后面写 0 到 1，再加影子多软、反弹光、反光、透光也行，1 是正常")?;
                let l = &mut self.r.look;
                for (to, v) in [&mut l.real, &mut l.soft, &mut l.bounce, &mut l.shine, &mut l.thru].into_iter().zip(n) {
                    *to = v;
                }
                l.real = l.real.min(1.);
                tell_real(l);
            }
            "sunfrom" => {
                let n = s.count(3, 3).filter(|n| n[1] >= 3.).ok_or("sunfrom 后面写太阳在哪边：向东、向上、向南各几米，向上至少 3")?;
                let from = v3(n[0], n[1], n[2]);
                self.r.look.from = from * (18. / from.length());
                println!("sunfrom {} {} {}", Short(n[0]), Short(n[1]), Short(n[2]));
            }
            "bake" => {
                let n = s.count(4, 7).ok_or("bake 后面写 x0 x1 z0 z1，再加几米一个点、算到几米高、每个点看几个方向也行")?;
                let or = |i: usize, usual: f32| n.get(i).copied().unwrap_or(usual);
                self.r.bake(Rect { x0: n[0], x1: n[1], z0: n[2], z1: n[3] }, or(4, 0.4), or(5, 8.), or(6, 192.) as u32)?;
            }
            "savelight" | "loadlight" => {
                let file = s.next().ok_or_else(|| format!("{c} 后面写哪个文件"))?;
                if c == "savelight" {
                    self.r.save_light(file)?
                } else {
                    self.r.load_light(file)?
                }
                println!("{c} {file}");
            }
            "grass" => {
                let n = s.count(4, 6).ok_or("grass 后面写 x0 x1 z0 z1，再加每平米几丛、最高几米也行")?;
                let or = |i: usize, usual: f32| n.get(i).copied().unwrap_or(usual);
                self.r.grass(Rect { x0: n[0], x1: n[1], z0: n[2], z1: n[3] }, or(4, 24.), or(5, 0.28))?;
            }
            "sheet" => {
                let name = s.name();
                if self.taken.contains(name) {
                    return Err(format!("sheet 后面先写一个新名字，{name} 已经是截图了"));
                }
                let _ = fs::remove_file(pics::path(self.out, name)); // 上次拼的不留着，免得看错
                let from: Vec<String> = std::iter::from_fn(|| s.next()).map(String::from).collect();
                if from.len() < 2 {
                    return Err("sheet 后面要写名字，再写至少两张图".into());
                }
                from.iter().try_for_each(|f| self.took(f))?;
                pics::sheet(self.out, name, &from)?;
            }
            _ => return Err(format!("不认识的命令 {c}")),
        }
        Ok(())
    }
}

pub(crate) fn run_script(file: &str, args: &Args, g: &mut dyn App, r: &mut Renderer) -> i32 {
    let text = fs::read(file).unwrap_or_else(|_| fail(&format!("读不到文件：{file}")));
    let text = String::from_utf8_lossy(&text);
    let mut s = Script { g, r, out: &args.out, keep: args.keep, gpu: args.gpu, t: 2., taken: BTreeSet::new() };
    let mut bad = false;
    // 有的编辑器存的开头多三个字节
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.split(" # ").next().unwrap_or("").trim(); // 写在命令后面的注释
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        set_row(i as u32 + 1);
        if let Err(why) = s.run(line) {
            bad = true;
            println!("FAIL 第 {} 行：{why}", i + 1);
        }
    }
    set_row(0);
    i32::from(bad)
}
