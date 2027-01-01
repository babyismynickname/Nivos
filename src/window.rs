//! 窗口、鼠标键盘、出错弹窗、崩溃时说一声。直接叫 SDL 和系统的地方，除了显卡都在这里
#![allow(unsafe_code)]
use crate::util::{fail, row};
use sdl3_sys::everything::*;
use std::ffi::{CStr, CString};
use std::ptr::null_mut;
use std::rc::Rc;

struct Win(*mut SDL_Window);
impl Drop for Win {
    fn drop(&mut self) {
        // SAFETY: 是我们建的，最后一份引用没了才关
        unsafe { SDL_DestroyWindow(self.0) }
    }
}
#[derive(Clone)]
pub struct Window(Rc<Win>);

/// 这一帧玩家做了什么
#[derive(Default)]
pub struct Input {
    pub quit: bool,
    /// 这一帧按下了左键，在窗口的哪里：都是 0 到 1
    pub click: Option<(f32, f32)>,
    /// 按了 1、2、3：是 0、1、2
    pub digit: Option<usize>,
    /// 左键现在按着，鼠标在哪
    pub down: Option<(f32, f32)>,
}

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// headless：不要手柄
pub fn init(headless: bool) {
    let what = if headless { SDL_INIT_VIDEO } else { SDL_INIT_VIDEO | SDL_INIT_GAMEPAD };
    // SAFETY: 只在主线程上叫一次
    if !unsafe { SDL_Init(what) } {
        fail("SDL 启动不了");
    }
}
/// SDL 最近一次出的错；没有就是空的
pub fn error() -> String {
    // SAFETY: SDL_GetError 总是回合法的字符串
    unsafe { CStr::from_ptr(SDL_GetError()) }.to_string_lossy().into_owned()
}
pub fn message(title: &str, text: &str) {
    let (title, text) = (c(title), c(text));
    // SAFETY: 两个字符串活到这次调用之后；窗口可以是空的
    unsafe { SDL_ShowSimpleMessageBox(SDL_MESSAGEBOX_ERROR, title.as_ptr(), text.as_ptr(), null_mut()) };
}
pub fn hint(name: &str) -> bool {
    let name = c(name);
    // SAFETY: 名字活到这次调用之后
    unsafe { SDL_GetHintBoolean(name.as_ptr(), false) }
}

impl Window {
    pub fn open(title: &str, full: bool) -> Window {
        let mut room = SDL_Rect { x: 0, y: 0, w: 1920, h: 1080 };
        let title = c(title);
        // SAFETY: room、title 活到这几次调用之后；回来的指针查过
        let ptr = unsafe {
            SDL_GetDisplayUsableBounds(SDL_GetPrimaryDisplay(), &mut room);
            let mut flags = SDL_WINDOW_RESIZABLE | SDL_WINDOW_HIGH_PIXEL_DENSITY;
            // 高 1080 时一格正好占 2×2 个像素；屏幕放不下就最大化
            if room.w <= 1940 || room.h <= 1120 {
                flags |= SDL_WINDOW_MAXIMIZED;
            }
            if full {
                flags |= SDL_WINDOW_FULLSCREEN;
            }
            SDL_CreateWindow(title.as_ptr(), 1920, 1080, flags)
        };
        if ptr.is_null() {
            fail("窗口打不开");
        }
        Window(Rc::new(Win(ptr)))
    }
    pub(crate) fn ptr(&self) -> *mut SDL_Window {
        self.0.0
    }
    pub fn title(&self, title: &str) {
        let title = c(title);
        // SAFETY: 窗口开着，标题活到这次调用之后
        unsafe { SDL_SetWindowTitle(self.ptr(), title.as_ptr()) };
    }
    /// 宽和高，和鼠标的位置一个单位
    pub fn size(&self) -> (i32, i32) {
        let (mut w, mut h) = (0, 0);
        // SAFETY: 窗口开着
        unsafe { SDL_GetWindowSize(self.ptr(), &mut w, &mut h) };
        (w.max(1), h.max(1))
    }
    /// 收这一帧的输入；F11 换全屏在这里就办了
    pub fn input(&self) -> Input {
        let mut out = Input::default();
        let (w, h) = self.size();
        let share = |x: f32, y: f32| (x / w as f32, y / h as f32);
        let mut e = SDL_Event::default();
        // SAFETY: 都在主线程上；读联合体之前先看是哪一种
        unsafe {
            while SDL_PollEvent(&mut e) {
                match SDL_EventType(e.r#type) {
                    SDL_EVENT_QUIT => out.quit = true,
                    SDL_EVENT_MOUSE_BUTTON_DOWN if i32::from(e.button.button) == SDL_BUTTON_LEFT => out.click = Some(share(e.button.x, e.button.y)),
                    SDL_EVENT_KEY_DOWN if !e.key.repeat => match e.key.key {
                        SDLK_ESCAPE => out.quit = true,
                        SDLK_1 => out.digit = Some(0),
                        SDLK_2 => out.digit = Some(1),
                        SDLK_3 => out.digit = Some(2),
                        SDLK_F11 => {
                            let full = SDL_GetWindowFlags(self.ptr()) & SDL_WINDOW_FULLSCREEN != 0;
                            SDL_SetWindowFullscreen(self.ptr(), !full);
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            let (mut x, mut y) = (0., 0.);
            if SDL_GetMouseState(&mut x, &mut y) & SDL_BUTTON_LMASK != 0 {
                out.down = Some(share(x, y));
            }
        }
        out
    }
}

/// 自检跑到一半崩了：说出是哪一行。前面几行的回答已经打出去了
fn crashed(why: &str) -> ! {
    match row() {
        0 => println!("FAIL 还没开始跑脚本，读场景和模型时就崩了（{why}）"),
        n => println!("FAIL 第 {n} 行：程序跑到这里崩了（{why}）"),
    }
    std::process::exit(3);
}
pub fn watch_crash() {
    std::panic::set_hook(Box::new(|p| crashed(&p.to_string().replace('\n', " "))));
    // 显卡驱动、SDL 里面崩了，Rust 管不到，问系统要
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Pointers {
            record: *const u32, // 第一个数就是错误号
            context: *const u8,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetUnhandledExceptionFilter(f: extern "system" fn(*const Pointers) -> i32) -> *const u8;
        }
        extern "system" fn filter(p: *const Pointers) -> i32 {
            // SAFETY: 系统交来的指针在这次调用里有效
            let code = unsafe { p.as_ref().and_then(|p| p.record.as_ref()) }.copied().unwrap_or(0);
            crashed(&format!("{code:08x}"))
        }
        // SAFETY: filter 的样子和系统要的一样，一直都在
        unsafe { SetUnhandledExceptionFilter(filter) };
    }
}
