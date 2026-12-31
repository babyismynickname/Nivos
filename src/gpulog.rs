//! 显卡错误检查：打开 DirectX 自带的检查，把它和 SDL 说的话收起来，同样的只说一遍
#![allow(unsafe_code)]
use crate::util::row;
use sdl3_sys::everything::*;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::{Mutex, MutexGuard, PoisonError};

struct Said {
    /// 去掉了数字和地址的，用来认是不是同一句
    key: String,
    text: String,
    times: u32,
    /// 第一次是脚本第几行，0 是读场景的时候
    row: u32,
}
/// 显卡驱动可能在别的线程里说。空的就是没在收
static ALL: Mutex<Option<Vec<Said>>> = Mutex::new(None);
fn all() -> MutexGuard<'static, Option<Vec<Said>>> {
    ALL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn key(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some(hex) = rest.strip_prefix("0x") {
            rest = hex.trim_start_matches(|c: char| c.is_ascii_hexdigit());
            out.push('#');
        } else if c.is_ascii_digit() {
            rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
            out.push('#');
        } else {
            rest = &rest[c.len_utf8()..];
            out.push(c);
        }
    }
    out
}
fn take(text: String) {
    if let Some(all) = all().as_mut() {
        let key = key(&text);
        match all.iter_mut().find(|s| s.key == key) {
            Some(s) => s.times += 1,
            None => all.push(Said { key, text, times: 1, row: row() }),
        }
    }
}

/// SDL 自己的断言：记下来接着跑，免得弹窗停在那里
unsafe extern "C" fn asserted(a: *const SDL_AssertData, _: *mut c_void) -> SDL_AssertState {
    // SAFETY: SDL 交来的数据在这次调用里有效
    let (what, place) = unsafe { (text((*a).condition), text((*a).function)) };
    take(format!("SDL：{what}（{place}）"));
    SDL_ASSERTION_IGNORE
}
unsafe extern "C" fn logged(_: *mut c_void, kind: c_int, level: SDL_LogPriority, message: *const c_char) {
    // SAFETY: 同上
    let message = unsafe { text(message) };
    if message.contains("WinPixEventRuntime") {
        return; // 没装调试用的附加工具，和对错无关
    }
    if SDL_LogCategory(kind) == SDL_LOG_CATEGORY_GPU && level >= SDL_LOG_PRIORITY_WARN {
        take(message);
    } else if level >= SDL_LOG_PRIORITY_ERROR {
        eprintln!("{message}");
    }
}
/// SAFETY: p 要么是空的，要么是合法的字符串
unsafe fn text(p: *const c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

/// 检查能不能用；回错的是缺什么
pub fn ready() -> nivos_core::Result<()> {
    if !cfg!(windows) {
        return Err("显卡的检查只有 Windows 上有".into());
    }
    // SAFETY: 名字是常量；打开了就关上
    unsafe {
        let m = SDL_LoadObject(c"d3d12SDKLayers.dll".as_ptr());
        if m.is_null() {
            SDL_ClearError();
            return Err("显卡的检查用不了：在 Windows 的「可选功能」里装上「图形工具」".into());
        }
        SDL_UnloadObject(m);
    }
    Ok(())
}

/// 建显卡设备之前调。deep：打开显卡的检查；不开也会接住 SDL 自己的断言
pub fn watch(deep: bool) {
    *all() = Some(vec![]);
    // SAFETY: 两个函数一直都在；字符串是常量
    unsafe {
        SDL_SetAssertionHandler(Some(asserted), std::ptr::null_mut());
        if !deep {
            return;
        }
        SDL_SetHint(c"NIVOS_GPU_DEBUG".as_ptr(), c"1".as_ptr());
        SDL_SetLogPriority(SDL_LOG_CATEGORY_GPU.0, SDL_LOG_PRIORITY_WARN);
        SDL_SetLogOutputFunction(Some(logged), std::ptr::null_mut());
    }
    #[cfg(windows)]
    check_shaders();
}

/// 连着色器里怎么用贴图、缓冲也查，慢一些
#[cfg(windows)]
fn check_shaders() {
    /// ID3D12Debug1 的前几个函数，顺序照 d3d12sdklayers.h
    #[repr(C)]
    struct Table {
        query: *const c_void,
        add: *const c_void,
        release: unsafe extern "system" fn(*mut Debug) -> u32,
        enable: *const c_void,
        gpu_based: unsafe extern "system" fn(*mut Debug, i32),
    }
    #[repr(C)]
    struct Debug {
        table: *const Table,
    }
    type Get = unsafe extern "system" fn(*const u128, *mut *mut Debug) -> i32;
    /// affaa4ca-63fe-4d8e-b8ad-159000af4304，照内存里的样子
    static ID: u128 = u128::from_le_bytes([0xca, 0xa4, 0xfa, 0xaf, 0xfe, 0x63, 0x8e, 0x4d, 0xb8, 0xad, 0x15, 0x90, 0x00, 0xaf, 0x43, 0x04]);
    // SAFETY: 函数的样子和上面的表照系统的头文件写；拿到的东西用完就还。d3d12.dll 不卸，显卡还要用
    unsafe {
        let m = SDL_LoadObject(c"d3d12.dll".as_ptr());
        if m.is_null() {
            return;
        }
        let Some(get) = SDL_LoadFunction(m, c"D3D12GetDebugInterface".as_ptr()) else { return };
        let get: Get = std::mem::transmute(get);
        let mut d = std::ptr::null_mut();
        if get(&ID, &mut d) >= 0 && !d.is_null() {
            ((*(*d).table).gpu_based)(d, 1);
            ((*(*d).table).release)(d);
        }
    }
}

/// 打出收到的，回有几种。之后的不再收：程序退出时显卡会把没释放的东西报一大串，不用管
pub fn report() -> usize {
    let said = all().take().unwrap_or_default();
    for s in &said {
        let place = if s.row > 0 { format!("第 {} 行", s.row) } else { "读场景的时候".into() };
        let text: String = s.text.chars().take(400).map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
        println!("gpu {} 次，第一次在{place}：{text}", s.times);
    }
    said.len()
}

#[cfg(test)]
mod tests {
    #[test]
    fn same_words() {
        assert_eq!(super::key("画布 0x00fA1 差 12 个"), "画布 # 差 # 个");
    }
}
