//! 坏掉的场景包和模型只能回一句哪里不对，不能崩、不能卡住。每次都用同一串随机数，结果不会变。
//! 想拿真的文件试：NIVOS_FUZZ=文件夹 cargo test --release，里面的 glb、gltf、bin 都会被弄坏了读
use nivos_core::nav::Nav;
use nivos_core::{Scene, model};
use std::path::Path;

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}
/// 改几个字节、砍掉一截
fn spoil(good: &[u8], d: &mut Dice, head: usize) -> Vec<u8> {
    let mut b = good.to_vec();
    for _ in 0..1 + d.roll(4) {
        let within = if d.roll(4) > 0 { head.min(b.len()) } else { b.len() };
        let at = d.roll(within);
        match d.roll(4) {
            0 => b[at] = d.roll(256) as u8,
            1 => b[at] = b'0' + d.roll(10) as u8,
            2 => b[at] = [0, 0xff, 0x7f, 0x80][d.roll(4)],
            _ if d.roll(8) == 0 => b.truncate(at.max(1)),
            _ => {}
        }
    }
    b
}

fn u(v: &mut Vec<u8>, all: &[i32]) {
    all.iter().for_each(|n| v.extend(n.to_le_bytes()));
}
fn f(v: &mut Vec<u8>, all: &[f32]) {
    all.iter().for_each(|n| v.extend(n.to_le_bytes()));
}
/// 一块三角形的地、一块障碍
fn scene() -> Vec<u8> {
    let mut v = b"TOWN".to_vec();
    u(&mut v, &[1, 0, 1, -1, 1, 0, 0, 0, 0]);
    f(&mut v, &[1.; 12]);
    u(&mut v, &[1, 0, 0, 3, 3, 3, 0]);
    f(&mut v, &[0., 0., 0., 9.]);
    for p in [[-5., 0., -5.], [5., 0., -5.], [0., 0., 5.]] {
        f(&mut v, &p);
        v.extend([0; 24]);
    }
    u(&mut v, &[0, 1, 2, 1]);
    f(&mut v, &[-1., 1., -1., 1.]);
    u(&mut v, &[1]);
    f(&mut v, &[-4., 4., -4., 4.]);
    f(&mut v, &[0.; 6]);
    u(&mut v, &[0]);
    v
}
const MODEL: &str = r#"{"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0,"children":[1]},{"translation":[0,1,0]}],
"meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1,"material":0}]}],"materials":[{"alphaMode":"BLEND"}],
"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":1,"componentType":5121,"count":3,"type":"SCALAR"}],
"bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":3}],
"buffers":[{"byteLength":39,"uri":"data:application/octet-stream;base64,AAAAAAAAAAAAAAAAAACAPwAAAAAAAAAAAAAAAAAAgD8AAAAAAAEC"}]}"#;

fn read_scene(b: Vec<u8>) -> bool {
    let Ok(s) = Scene::parse(b) else { return false };
    let nav = Nav::new(&s, vec![]);
    nav.route(-3., -3., 3., 3.);
    s.hit(nivos_core::v3(0., 5., 0.1), nivos_core::v3(0., -1., 0.), 9.);
    (0..s.textures.len()).for_each(|i| drop(s.picture(i)));
    true
}

#[test]
fn walks_around() {
    let s = Scene::parse(scene()).unwrap();
    let path = Nav::new(&s, vec![]).route(-3., 0., 3., 0.);
    assert!(path.len() > 1, "要绕开中间的障碍");
    let end = path.last().unwrap();
    assert_eq!((end.x, end.z), (3., 0.));
}

#[test]
fn spoiled_scene() {
    let mut d = Dice(7);
    assert!(read_scene(scene()));
    for _ in 0..20000 {
        read_scene(spoil(&scene(), &mut d, usize::MAX));
    }
}

#[test]
fn spoiled_model() {
    let dir = std::env::temp_dir().join(format!("nivos-broken-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let read = |name: &str, b: &[u8]| {
        let p = dir.join(name);
        std::fs::write(&p, b).unwrap();
        model::load_model(p.to_str().unwrap()).map(|m| m.verts.len())
    };
    assert_eq!(read("good.gltf", MODEL.as_bytes()), Ok(3));
    let mut d = Dice(11);
    for _ in 0..3000 {
        let _ = read("bad.gltf", &spoil(MODEL.as_bytes(), &mut d, usize::MAX));
    }
    for file in std::env::var("NIVOS_FUZZ").iter().flat_map(|f| std::fs::read_dir(Path::new(f)).unwrap().flatten()) {
        let good = std::fs::read(file.path()).unwrap();
        let name = file.file_name().into_string().unwrap();
        for _ in 0..400 {
            let bad = spoil(&good, &mut d, 4000);
            match name.rsplit('.').next() {
                Some("glb" | "gltf") => drop(read(&name, &bad)),
                Some("bin") => drop(read_scene(bad)),
                _ => break,
            }
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}
