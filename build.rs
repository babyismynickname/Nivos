//! 编译着色器，编进程序里；告诉链接器 SDL3 在哪
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, thread};

/// 文件名、哪一种、几组开关：每组编一份，名字是「文件名.开关_开关」
const SHADERS: &[(&str, &str, &[&str])] = &[
    ("scene.vert", "vs", &["", "SHADOW", "WHO"]),
    ("scene.frag", "ps", &["", "CUT", "UNLIT", "REAL", "CUT_REAL", "WHY", "CUT_WHY", "UNLIT_WHY"]),
    ("shadow.frag", "ps", &["", "CUT"]),
    ("pick.frag", "ps", &["", "PET"]),
    ("pet.vert", "vs", &["", "LINE"]),
    ("pet.frag", "ps", &["", "LINE"]),
    ("post.vert", "vs", &[""]),
    ("comp.frag", "ps", &["", "REAL", "WHY"]),
    ("bright.frag", "ps", &[""]),
    ("blur.frag", "ps", &[""]),
    ("fin.frag", "ps", &["", "WHY"]),
];

fn find_dxc() -> Option<PathBuf> {
    if let Some(p) = env::var_os("NIVOS_DXC") {
        return Some(p.into());
    }
    let kits = PathBuf::from(env::var_os("ProgramFiles(x86)")?).join(r"Windows Kits\10\bin");
    let mut all: Vec<_> = fs::read_dir(kits).ok()?.flatten().map(|d| d.path().join(r"x64\dxc.exe")).filter(|p| p.exists()).collect();
    all.sort();
    all.pop()
}

fn compile(dxc: &Path, root: &Path, out: &Path, file: &str, stage: &str, defs: &str) -> Result<String, String> {
    let name = if defs.is_empty() { file.to_string() } else { format!("{file}.{defs}") };
    let to = out.join(format!("{name}.dxil"));
    let mut c = Command::new(dxc);
    c.current_dir(root).args(["-nologo", "-T", &format!("{stage}_6_0"), "-E", "main"]);
    for d in defs.split('_').filter(|d| !d.is_empty()) {
        c.args(["-D", &format!("{d}=1")]);
    }
    // 源文件用相对路径，免得中文路径出问题
    let r = c.arg(format!("shaders/{file}.hlsl")).arg("-Fo").arg(&to).output().map_err(|e| format!("dxc 跑不起来：{e}"))?;
    if !r.status.success() {
        return Err(format!("着色器 {name} 编译不过：\n{}{}", String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr)));
    }
    Ok(format!("    ({name:?}, include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}.dxil\"))),\n"))
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=shaders");
    println!("cargo::rerun-if-env-changed=NIVOS_DXC");
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());

    let arch = if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") { "arm64" } else { "x64" };
    let lib = root.join("third_party/SDL3/lib").join(arch);
    if !lib.join("SDL3.lib").exists() {
        println!("cargo::error=third_party/SDL3 里没有 SDL3，按 说明.md 补上");
    }
    println!("cargo::rustc-link-search=native={}", lib.display());

    let Some(dxc) = find_dxc() else {
        println!("cargo::error=找不到着色器编译器 dxc.exe，要装 Windows SDK，或者用环境变量 NIVOS_DXC 指过去");
        return;
    };
    let done: Vec<_> = thread::scope(|s| {
        let (dxc, root, out) = (&dxc, &root, &out);
        let all = SHADERS.iter().flat_map(|&(file, stage, defs)| defs.iter().map(move |&d| (file, stage, d)));
        let all: Vec<_> = all.map(|(file, stage, d)| s.spawn(move || compile(dxc, root, out, file, stage, d))).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let mut list = String::from("&[\n");
    for d in done {
        match d {
            Ok(line) => list += &line,
            Err(why) => why.lines().for_each(|l| println!("cargo::error={l}")),
        }
    }
    fs::write(out.join("shaders.rs"), list + "]\n").unwrap();
}
