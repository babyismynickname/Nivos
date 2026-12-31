//! 图片：读 png、jpg，存 png。都是一个点四个字节：红绿蓝和透明度
use crate::Result;
use image::{ImageReader, RgbaImage, imageops};
use std::io::Cursor;
use std::path::Path;

#[derive(Clone, PartialEq)]
pub struct Picture(RgbaImage);

impl Picture {
    pub fn new(w: u32, h: u32, color: [u8; 4]) -> Picture {
        Picture(RgbaImage::from_pixel(w, h, image::Rgba(color)))
    }
    /// 点的个数对不上就回空的
    pub fn from_raw(w: u32, h: u32, px: Vec<u8>) -> Option<Picture> {
        RgbaImage::from_raw(w, h, px).map(Picture)
    }
    /// 解不开、不完整的回空的
    pub fn decode(data: &[u8]) -> Option<Picture> {
        if !complete(data) {
            return None;
        }
        let r = ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
        Some(Picture(r.decode().ok()?.into_rgba8()))
    }
    pub fn load(path: impl AsRef<Path>) -> Option<Picture> {
        Picture::decode(&std::fs::read(path).ok()?)
    }
    pub fn save(&self, path: impl AsRef<Path>) -> bool {
        self.0.save_with_format(path, image::ImageFormat::Png).is_ok()
    }
    pub fn w(&self) -> u32 {
        self.0.width()
    }
    pub fn h(&self) -> u32 {
        self.0.height()
    }
    pub fn px(&self) -> &[u8] {
        self.0.as_raw()
    }
    pub fn at(&self, x: u32, y: u32) -> [u8; 4] {
        self.0.get_pixel(x, y).0
    }
    /// 上下翻过来
    pub fn flip(&mut self) {
        imageops::flip_vertical_in_place(&mut self.0);
    }
    pub fn crop(&self, x: u32, y: u32, w: u32, h: u32) -> Picture {
        Picture(imageops::crop_imm(&self.0, x, y, w, h).to_image())
    }
    /// 贴一张上去，左上角在 (x, y)，超出去的不要
    pub fn paste(&mut self, from: &Picture, x: u32, y: u32) {
        imageops::replace(&mut self.0, &from.0, x.into(), y.into());
    }
    pub fn fill(&mut self, x: u32, y: u32, w: u32, h: u32, color: [u8; 4]) {
        for j in y..(y + h).min(self.h()) {
            for i in x..(x + w).min(self.w()) {
                self.0.put_pixel(i, j, image::Rgba(color));
            }
        }
    }
}

/// 只有前半截的 jpg 有的解码也解得开，剩下的是灰的：先看有没有结尾
fn complete(data: &[u8]) -> bool {
    if !data.starts_with(&[0xff, 0xd8]) {
        return true; // png 解码时自己会查
    }
    let mut head = 2; // 跳过前面的附加信息，里面的小图自己也有结尾
    while data.len() > head + 4 && data[head] == 0xff && data[head + 1] != 0xda {
        head += 2 + (usize::from(data[head + 2]) << 8 | usize::from(data[head + 3]));
    }
    data.get(head..).is_some_and(|rest| rest.windows(2).any(|w| w == [0xff, 0xd9]))
}

/// 读文件，读不到就说是哪个
pub fn read_file(path: impl AsRef<Path>) -> Result<Vec<u8>> {
    let path = path.as_ref();
    std::fs::read(path).map_err(|e| format!("读不到文件：{}（{e}）", path.display()))
}
