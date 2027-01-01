//! 小数学库。矩阵按列存，和网页版（three.js）、着色器一致
use bytemuck::{Pod, Zeroable};
use std::f32::consts::PI;
use std::ops::{Add, Mul, Sub};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

impl Add for V3 {
    type Output = V3;
    fn add(self, b: V3) -> V3 {
        v3(self.x + b.x, self.y + b.y, self.z + b.z)
    }
}
impl Sub for V3 {
    type Output = V3;
    fn sub(self, b: V3) -> V3 {
        v3(self.x - b.x, self.y - b.y, self.z - b.z)
    }
}
impl Mul<f32> for V3 {
    type Output = V3;
    fn mul(self, s: f32) -> V3 {
        v3(self.x * s, self.y * s, self.z * s)
    }
}
impl V3 {
    pub fn min(self, b: V3) -> V3 {
        v3(self.x.min(b.x), self.y.min(b.y), self.z.min(b.z))
    }
    pub fn max(self, b: V3) -> V3 {
        v3(self.x.max(b.x), self.y.max(b.y), self.z.max(b.z))
    }
    pub fn dot(self, b: V3) -> f32 {
        self.x * b.x + self.y * b.y + self.z * b.z
    }
    pub fn cross(self, b: V3) -> V3 {
        v3(self.y * b.z - self.z * b.y, self.z * b.x - self.x * b.z, self.x * b.y - self.y * b.x)
    }
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn normalize(self) -> V3 {
        let l = self.length();
        if l > 0. { self * (1. / l) } else { self }
    }
    pub fn v4(self, w: f32) -> V4 {
        v4(self.x, self.y, self.z, w)
    }
}
impl From<[f32; 3]> for V3 {
    fn from(p: [f32; 3]) -> V3 {
        v3(p[0], p[1], p[2])
    }
}
/// 还什么都没装进去的方框：(最小角, 最大角)
pub const EMPTY: (V3, V3) = (v3(1e9, 1e9, 1e9), v3(-1e9, -1e9, -1e9));

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct V4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}
pub const fn v4(x: f32, y: f32, z: f32, w: f32) -> V4 {
    V4 { x, y, z, w }
}

pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let x = ((x - a) / (b - a)).clamp(0., 1.);
    x * x * (3. - 2. * x)
}

#[derive(Clone, Copy)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}
impl Quat {
    /// 不转
    pub const NONE: Quat = Quat { x: 0., y: 0., z: 0., w: 1. };
    pub fn axis(a: V3, r: f32) -> Quat {
        let s = (r / 2.).sin();
        Quat { x: a.x * s, y: a.y * s, z: a.z * s, w: (r / 2.).cos() }
    }
    /// 先绕 z、再绕 y、最后绕 x（three.js 默认的 XYZ 顺序）
    pub fn euler(x: f32, y: f32, z: f32) -> Quat {
        Quat::axis(v3(1., 0., 0.), x) * Quat::axis(v3(0., 1., 0.), y) * Quat::axis(v3(0., 0., 1.), z)
    }
}
impl Mul for Quat {
    type Output = Quat;
    fn mul(self, b: Quat) -> Quat {
        let a = self;
        Quat {
            x: a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
            y: a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
            z: a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
            w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Mat {
    pub m: [f32; 16],
}
impl Mat {
    pub const ONE: Mat = Mat { m: [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.] };
    pub fn at(&self, row: usize, col: usize) -> f32 {
        self.m[col * 4 + row]
    }
    pub fn set(&mut self, row: usize, col: usize, v: f32) {
        self.m[col * 4 + row] = v;
    }
    pub fn mul(&self, p: V3, w: f32) -> V4 {
        let m = &self.m;
        v4(
            m[0] * p.x + m[4] * p.y + m[8] * p.z + m[12] * w,
            m[1] * p.x + m[5] * p.y + m[9] * p.z + m[13] * w,
            m[2] * p.x + m[6] * p.y + m[10] * p.z + m[14] * w,
            m[3] * p.x + m[7] * p.y + m[11] * p.z + m[15] * w,
        )
    }
    pub fn point(&self, p: V3) -> V3 {
        let r = self.mul(p, 1.);
        v3(r.x, r.y, r.z)
    }
    pub fn compose(t: V3, q: Quat, s: V3) -> Mat {
        let Quat { x, y, z, w } = q;
        let c = [
            [1. - 2. * (y * y + z * z), 2. * (x * y + w * z), 2. * (x * z - w * y)],
            [2. * (x * y - w * z), 1. - 2. * (x * x + z * z), 2. * (y * z + w * x)],
            [2. * (x * z + w * y), 2. * (y * z - w * x), 1. - 2. * (x * x + y * y)],
        ];
        let mut r = Mat::ONE;
        for (i, k) in [s.x, s.y, s.z].into_iter().enumerate() {
            for j in 0..3 {
                r.set(j, i, c[i][j] * k);
            }
        }
        r.m[12] = t.x;
        r.m[13] = t.y;
        r.m[14] = t.z;
        r
    }
    /// 看向 to 的视图矩阵，上方是 +y
    pub fn look_at(eye: V3, to: V3) -> Mat {
        let z = (eye - to).normalize();
        let x = v3(0., 1., 0.).cross(z).normalize();
        let y = z.cross(x);
        let mut r = Mat::ONE;
        for (i, a) in [x, y, z].into_iter().enumerate() {
            r.set(i, 0, a.x);
            r.set(i, 1, a.y);
            r.set(i, 2, a.z);
            r.set(i, 3, -a.dot(eye));
        }
        r
    }
    /// 深度是 0 到 1，ortho 也是
    pub fn perspective(fov_y: f32, aspect: f32, n: f32, f: f32) -> Mat {
        let mut r = Mat::ONE;
        let t = 1. / (fov_y / 2.).tan();
        r.set(0, 0, t / aspect);
        r.set(1, 1, t);
        r.set(2, 2, -f / (f - n));
        r.set(2, 3, -f * n / (f - n));
        r.set(3, 2, -1.);
        r.set(3, 3, 0.);
        r
    }
    pub fn ortho(l: f32, r_: f32, b: f32, t: f32, n: f32, f: f32) -> Mat {
        let mut r = Mat::ONE;
        r.set(0, 0, 2. / (r_ - l));
        r.set(1, 1, 2. / (t - b));
        r.set(2, 2, -1. / (f - n));
        r.set(0, 3, -(r_ + l) / (r_ - l));
        r.set(1, 3, -(t + b) / (t - b));
        r.set(2, 3, -n / (f - n));
        r
    }
}
impl Mul for Mat {
    type Output = Mat;
    fn mul(self, b: Mat) -> Mat {
        let mut r = Mat::ONE;
        for c in 0..4 {
            for i in 0..4 {
                let mut s = 0.;
                for k in 0..4 {
                    s += self.at(i, k) * b.at(k, c);
                }
                r.set(i, c, s);
            }
        }
        r
    }
}

pub fn radians(degrees: f32) -> f32 {
    degrees * PI / 180.
}
/// 屏幕上的颜色（0 到 255）→ 线性
pub fn linear(c: u8) -> f32 {
    let c = f32::from(c) / 255.;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
/// 0xrrggbb → 线性颜色
pub fn hex(h: u32) -> V3 {
    v3(linear((h >> 16) as u8), linear((h >> 8) as u8), linear(h as u8))
}
/// 存成半精度：顶点颜色、立体图用。太小的当 0，太大的到顶，尾数直接截断
pub fn to_half(f: f32) -> u16 {
    let x = f.to_bits();
    let sign = (x >> 16 & 0x8000) as u16;
    match (x >> 23 & 255) as i32 - 112 {
        ..=0 => sign,
        31.. => sign | 0x7bff,
        e => sign | (e as u16) << 10 | (x >> 13 & 1023) as u16,
    }
}
pub fn from_half(h: u16) -> f32 {
    let (e, m) = (i32::from(h >> 10 & 31), f32::from(h & 1023));
    let v = if e != 0 { (1. + m / 1024.) * 2f32.powi(e - 15) } else { m / 1024. * 2f32.powi(-14) };
    if h >> 15 != 0 { -v } else { v }
}
/// 四舍五入成法线存的整数
pub fn snorm(v: f32) -> i16 {
    v.round() as i32 as i16
}
