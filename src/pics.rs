//! 检查脚本用的看图工具：和底图比、并排比、量颜色。只读写 png，不碰显卡。
//! 都打一行结果，图都在 dir 里、按名字找
use crate::util::Short;
use nivos_core::Result;
use nivos_core::picture::Picture;

/// 画面的一块：从左上角 (u0, v0) 到右下角 (u1, v1)，都是占画面的几成
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
}
impl Area {
    pub const ALL: Area = Area { u0: 0., v0: 0., u1: 1., v1: 1. };
    /// w、h 这么大的图上是哪些点：x0、y0、x1、y1，至少一个点
    pub fn dots(&self, w: u32, h: u32) -> (u32, u32, u32, u32) {
        let (x0, y0) = (((self.u0 * w as f32) as u32).min(w - 1), ((self.v0 * h as f32) as u32).min(h - 1));
        (x0, y0, ((self.u1 * w as f32 + 0.5) as u32).clamp(x0 + 1, w), ((self.v1 * h as f32 + 0.5) as u32).clamp(y0 + 1, h))
    }
}

pub fn path(dir: &str, name: &str) -> String {
    format!("{dir}/{name}.png")
}
fn load_shot(dir: &str, name: &str) -> Result<Picture> {
    Picture::load(path(dir, name)).ok_or_else(|| format!("截图读不出来：{name}"))
}

/// 和 keep 里的底图比；most 不空时，变了超过百分之几就算错。有变化时把变了的那块前后并排存成 名字.diff.png
pub fn compare(dir: &str, name: &str, most: Option<f32>) -> Result<()> {
    let side = format!("{dir}/{name}.diff.png");
    let _ = std::fs::remove_file(&side); // 上次的结果不留着，免得看错
    let a = Picture::load(format!("{dir}/keep/{name}.png")).ok_or_else(|| format!("没有底图，改之前先写 keep {name}"))?;
    let b = load_shot(dir, name)?;
    let (w, h) = (a.w(), a.h());
    if (w, h) != (b.w(), b.h()) {
        return Err(format!("大小不一样，底图 {w}x{h}，现在 {}x{}", b.w(), b.h()));
    }
    let (mut n, mut top, mut part) = (0, 0, [0; 9]);
    let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
    for (i, (p, q)) in a.px().chunks_exact(4).zip(b.px().chunks_exact(4)).enumerate() {
        let d = (0..3).map(|k| p[k].abs_diff(q[k])).max().unwrap_or(0);
        if d == 0 {
            continue; // 同一台电脑上同一份脚本截两次，一个点都不会差
        }
        let (x, y) = (i as u32 % w, i as u32 / w);
        n += 1;
        top = top.max(d);
        part[(y * 3 / h * 3 + x * 3 / w) as usize] += 1;
        (x0, x1, y0, y1) = (x0.min(x), x1.max(x + 1), y0.min(y), y1.max(y + 1));
    }
    if n == 0 {
        println!("diff {name} 没变");
        return Ok(());
    }
    let share = n as f32 * 100. / (w * h) as f32;
    const WHERE: [&str; 9] = ["左上", "正上", "右上", "左边", "正中", "右边", "左下", "正下", "右下"];
    let k = (0..9).rev().max_by_key(|&k| part[k]).unwrap_or(0);
    println!(
        "diff {name} 变了 {n} 个点 {share:.3}%，最大差 {top}（满分 255）；右 {:.2} 到 {:.2}，下 {:.2} 到 {:.2}；{}最多，占 {}%",
        x0 as f32 / w as f32,
        x1 as f32 / w as f32,
        y0 as f32 / h as f32,
        y1 as f32 / h as f32,
        WHERE[k],
        (f64::from(part[k]) * 100. / f64::from(n)) as i32
    );
    let (x0, y0) = (x0.saturating_sub(8), y0.saturating_sub(8)); // 留一点边，看得出是哪里
    let (rw, rh) = (w.min(x1 + 8) - x0, h.min(y1 + 8) - y0);
    let mut two = Picture::new(rw * 2 + 4, rh, [0; 4]);
    two.paste(&a.crop(x0, y0, rw, rh), 0, 0);
    two.paste(&b.crop(x0, y0, rw, rh), rw + 4, 0);
    if !two.save(&side) {
        return Err(format!("对比图存不了：{side}"));
    }
    match most {
        Some(most) if share > most => Err(format!("画面变了 {share:.3}%，超过了 {}%", Short(most))),
        _ => Ok(()),
    }
}

/// 0 到 9 的字，一行一个字节，最低位在最左边
const DIGITS: [[u8; 8]; 10] = [
    [0x3e, 0x63, 0x73, 0x7b, 0x6f, 0x67, 0x3e, 0],
    [0x0c, 0x0e, 0x0c, 0x0c, 0x0c, 0x0c, 0x3f, 0],
    [0x1e, 0x33, 0x30, 0x1c, 0x06, 0x33, 0x3f, 0],
    [0x1e, 0x33, 0x30, 0x1c, 0x30, 0x33, 0x1e, 0],
    [0x38, 0x3c, 0x36, 0x33, 0x7f, 0x30, 0x78, 0],
    [0x3f, 0x03, 0x1f, 0x30, 0x30, 0x33, 0x1e, 0],
    [0x1c, 0x06, 0x03, 0x1f, 0x33, 0x33, 0x1e, 0],
    [0x3f, 0x33, 0x30, 0x18, 0x0c, 0x0c, 0x0c, 0],
    [0x1e, 0x33, 0x33, 0x1e, 0x33, 0x33, 0x1e, 0],
    [0x1e, 0x33, 0x33, 0x3e, 0x30, 0x18, 0x0e, 0],
];

/// 几张一样大的图拼成一张，左上角标 1、2、3
pub fn sheet(dir: &str, name: &str, from: &[String]) -> Result<()> {
    const GAP: u32 = 6;
    let pics = from.iter().map(|f| load_shot(dir, f)).collect::<Result<Vec<_>>>()?;
    let (w, h) = (pics[0].w(), pics[0].h());
    if let Some(i) = pics.iter().position(|p| (p.w(), p.h()) != (w, h)) {
        return Err(format!("{} 和 {} 不一样大，没法并排比", from[i], from[0]));
    }
    let n = pics.len() as u32;
    let cols = (1..).find(|c| c * c >= n).unwrap_or(1);
    let rows = n.div_ceil(cols);
    let (all_w, all_h) = (u64::from(cols) * u64::from(w + GAP), u64::from(rows) * u64::from(h + GAP));
    if all_w * all_h > 1 << 29 {
        return Err("拼不出来，图太大了".into());
    }
    let mut all = Picture::new(all_w as u32 - GAP, all_h as u32 - GAP, [255; 4]);
    let k = (h / 90).max(2); // 字一格 8 个点，按图的大小放大
    for (i, p) in pics.iter().enumerate() {
        let (x, y) = (i as u32 % cols * (w + GAP), i as u32 / cols * (h + GAP));
        all.paste(p, x, y);
        let no = (i + 1).to_string();
        all.fill(x, y, (no.len() as u32 * 8 + 4) * k, 12 * k, [20, 20, 20, 255]);
        for (at, digit) in no.bytes().enumerate() {
            for (row, line) in DIGITS[usize::from(digit - b'0')].iter().enumerate() {
                for bit in (0..8).filter(|b| line >> b & 1 == 1) {
                    all.fill(x + (at as u32 * 8 + 2 + bit) * k, y + (row as u32 + 2) * k, k, k, [255; 4]);
                }
            }
        }
    }
    if !all.save(path(dir, name)) {
        return Err(format!("拼好的图存不了：{name}"));
    }
    let list: String = from.iter().enumerate().map(|(i, f)| format!(" {}={f}", i + 1)).collect();
    println!("sheet {name}{list}");
    Ok(())
}

/// 截图只留这一块，回裁完多大。这个不打字
pub fn crop(dir: &str, name: &str, a: Area) -> Result<(u32, u32)> {
    let p = load_shot(dir, name)?;
    let (x, y) = ((a.u0 * p.w() as f32) as u32, (a.v0 * p.h() as f32) as u32);
    let w = ((a.u1 * p.w() as f32).ceil() as u32).clamp(x + 1, p.w()) - x;
    let h = ((a.v1 * p.h() as f32).ceil() as u32).clamp(y + 1, p.h()) - y;
    if p.crop(x, y, w, h).save(path(dir, name)) { Ok((w, h)) } else { Err(format!("图存不了：{name}")) }
}

/// 平均颜色、蓝红比、明暗
pub fn color(dir: &str, name: &str, a: Area) -> Result<()> {
    let p = load_shot(dir, name)?;
    let (x0, y0, x1, y1) = a.dots(p.w(), p.h());
    let (mut sum, mut light) = ([0f64; 3], [0u32; 256]);
    for y in y0..y1 {
        for x in x0..x1 {
            let [r, g, b, _] = p.at(x, y).map(u32::from);
            [r, g, b].iter().zip(&mut sum).for_each(|(&v, s)| *s += f64::from(v));
            light[((r * 299 + g * 587 + b * 114) / 1000) as usize] += 1;
        }
    }
    let n = f64::from((x1 - x0) * (y1 - y0));
    let at = |share: f64| {
        let mut c = 0.;
        light.iter().position(|&l| {
            c += f64::from(l);
            c >= n * share
        })
    };
    let [r, g, b] = sum.map(|s| s / n);
    let whole = |v: f64| (v + 0.5) as i32;
    println!(
        "color {name} 平均 #{:02x}{:02x}{:02x}，蓝比红 {:.2}，亮度 {}（最暗的 5% 不到 {}，最亮的 5% 超过 {}，满分 255）",
        whole(r),
        whole(g),
        whole(b),
        b / r.max(1.),
        whole(r * 0.299 + g * 0.587 + b * 0.114),
        at(0.05).unwrap_or(255),
        at(0.95).unwrap_or(255)
    );
    Ok(())
}
