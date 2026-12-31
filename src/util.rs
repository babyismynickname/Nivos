//! 出错怎么说、文件在哪、数字怎么打
use crate::window;
use std::fmt;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// 跑自检时为真：出错只打字，不弹窗
static HEADLESS: AtomicBool = AtomicBool::new(false);
/// 自检脚本跑到第几行，出错、崩溃时报出来；没在跑脚本是 0
static ROW: AtomicU32 = AtomicU32::new(0);
/// 出错弹窗的标题里用
pub static APP: OnceLock<String> = OnceLock::new();

pub fn headless() -> bool {
    HEADLESS.load(Ordering::Relaxed)
}
pub fn set_headless(on: bool) {
    HEADLESS.store(on, Ordering::Relaxed);
}
pub fn row() -> u32 {
    ROW.load(Ordering::Relaxed)
}
pub fn set_row(n: u32) {
    ROW.store(n, Ordering::Relaxed);
}

/// 接着跑不下去了：说一声就退出
pub fn fail(why: &str) -> ! {
    let mut s = if row() > 0 { format!("FAIL 第 {} 行：{why}", row()) } else { why.to_string() };
    let e = window::error();
    if !e.is_empty() {
        s += &format!("\n{e}");
    }
    eprintln!("{s}");
    if !headless() {
        window::message(&format!("{}打不开", APP.get().map_or("程序", |s| s)), &s);
    }
    std::process::exit(1);
}

/// assets 文件夹里的文件
pub fn asset(name: &str) -> String {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    let dir = DIR.get_or_init(|| {
        let exe = std::env::current_exe().unwrap_or_default();
        let base = exe.parent().map(PathBuf::from).unwrap_or_default();
        let all = ["assets", "../../assets"].map(|d| base.join(d));
        all.into_iter().find(|d| d.is_dir()).unwrap_or_else(|| fail("找不到 assets 文件夹"))
    });
    dir.join(name).to_string_lossy().into_owned()
}

/// 最多六位有效数字，后面不留 0
pub struct Short(pub f32);
impl fmt::Display for Short {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let v = f64::from(self.0);
        if v == 0. || !v.is_finite() {
            return write!(f, "{v}");
        }
        let e = format!("{v:.5e}");
        let (digits, power) = e.split_once('e').unwrap_or((&e, "0"));
        let power: i32 = power.parse().unwrap_or(0);
        let trim = |s: &str| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() };
        if (-4..6).contains(&power) {
            f.write_str(&trim(&format!("{v:.*}", (5 - power) as usize)))
        } else {
            write!(f, "{}e{}{:02}", trim(digits), if power < 0 { '-' } else { '+' }, power.abs())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Short;
    #[test]
    fn short() {
        for (v, s) in [
            (0.3, "0.3"),
            (-1.2, "-1.2"),
            (100., "100"),
            (1234567., "1.23457e+06"),
            (0.00001, "1e-05"),
            (9999.995, "10000"),
            (0., "0"),
            (2.45, "2.45"),
            (999999.9, "1e+06"),
        ] {
            assert_eq!(Short(v).to_string(), s);
        }
    }
}
