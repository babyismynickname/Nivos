//! 场景、寻路、障碍、读模型。不碰显卡和窗口，读坏了的文件只会回一句哪里不对，不会崩
pub mod app;
pub mod math;
pub mod model;
pub mod nav;
pub mod parts;
pub mod picture;
pub mod scene;
pub mod walls;

pub use app::*;
pub use math::*;
pub use scene::*;

/// 出错时说一句哪里不对
pub type Result<T> = std::result::Result<T, String>;
