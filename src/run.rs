//! 读命令行、开窗口、主循环。游戏实现的 App 在 core/src/app.rs
use crate::gpulog;
use crate::render::{Renderer, To};
use crate::script::run_script;
use crate::util::{APP, fail, set_headless};
use crate::window::{self, Window};
use nivos_core::app::App;
use std::time::Instant;

#[derive(Clone, Default)]
pub struct Args {
    /// --fullscreen
    pub full: bool,
    /// --script 文件：不开窗口，照脚本跑一遍
    pub script: Option<String>,
    /// --before 文件：开窗口玩之前先照脚本改好场景，试画面用；这时按 1、2、3 换光有多像真的
    pub before: Option<String>,
    /// --out 文件夹：截图存到哪
    pub out: String,
    /// --keep：脚本里的 diff 都当 keep，用同一份脚本留底图
    pub keep: bool,
    /// --gpu：打开显卡自带的错误检查，慢几倍；报了一条就算错
    pub gpu: bool,
    /// 什么时候打开的
    pub began: Option<Instant>,
}

/// 读命令行、启动 SDL、开窗口。跑脚本时不开窗口，回空的
pub fn start(title: &str) -> (Args, Option<Window>) {
    let mut args = Args { out: ".".into(), began: Some(Instant::now()), ..Default::default() };
    let mut all = std::env::args().skip(1);
    while let Some(a) = all.next() {
        match a.as_str() {
            "--fullscreen" => args.full = true,
            "--script" => args.script = all.next(),
            "--before" => args.before = all.next(),
            "--out" => args.out = all.next().unwrap_or_default(),
            "--keep" => args.keep = true,
            "--gpu" => args.gpu = true,
            _ => {}
        }
    }
    APP.get_or_init(|| title.into());
    let headless = args.script.is_some();
    set_headless(headless);
    if headless {
        window::watch_crash();
        if let Err(why) = if args.gpu { gpulog::ready() } else { Ok(()) } {
            fail(&why);
        }
        gpulog::watch(args.gpu);
    }
    window::init(headless);
    let win = (!headless).then(|| Window::open(title, args.full));
    (args, win)
}

/// 有脚本就跑脚本，回 0 或 1；没有就一直跑到关窗口
pub fn run(app: &mut dyn App, r: &mut Renderer, win: Option<&Window>, args: &Args) -> i32 {
    if let Some(script) = &args.script {
        r.resize(1920, 1080);
        println!("load {:.2}s textures={:.0}MB", args.began.map_or(0., |b| b.elapsed().as_secs_f64()), r.stats.texture_mb);
        let bad = run_script(script, args, app, r);
        let said = gpulog::report();
        if said > 0 {
            println!("FAIL 显卡或 SDL 报了 {said} 种问题");
        } else if args.gpu {
            println!("gpu 没有问题");
        }
        return i32::from(bad != 0 || said > 0);
    }
    let Some(win) = win else { return 1 };
    if let Some(script) = &args.before
        && run_script(script, args, app, r) != 0
    {
        fail(&format!("开窗口之前的脚本有错：{script}"));
    }
    let begin = Instant::now();
    let mut last = begin;
    let (mut next_aim, mut pressed) = (0., 0.); // 按住时，下次重新找路的时间；什么时候按下的
    loop {
        let input = win.input();
        if input.quit {
            break;
        }
        if let Some(k) = input.digit.filter(|_| args.before.is_some()) {
            r.look.real = [0., 0.4, 1.][k];
        }
        let mut cmd = r.dev.commands();
        let screen = cmd.screen();
        let now = Instant::now();
        let dt = (now - last).as_secs_f32().min(0.1);
        last = now;
        let t = (now - begin).as_secs_f64();
        if input.click.is_some() {
            pressed = t;
        }
        let held = input.down.is_some() && t - pressed > 0.25; // 按久一点才算「跟着走」
        app.hold(held);
        // 用按下那一刻的位置
        if let Some((u, v)) = input.click.or(input.down.filter(|_| held && t >= next_aim)) {
            let (w, h) = win.size();
            app.click(&r.scene, u, v, w as f32 / h as f32);
            next_aim = t + 0.1;
        }
        app.step(&mut r.scene, t, dt.max(1e-4), false);
        if let Some(title) = app.title() {
            win.title(&title);
        }
        match screen {
            Some((to, w, h)) => {
                r.resize(w, h);
                r.frame(&app.view(), &mut cmd, &to, To::Window, None);
                cmd.submit();
            }
            None => {
                cmd.submit();
                std::thread::sleep(std::time::Duration::from_millis(50)); // 最小化时歇着
            }
        }
    }
    0
}
