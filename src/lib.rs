//! Nivos：给 AI agent 和人一起做游戏用的小引擎。游戏实现 App，引擎把它跑起来
pub mod app;
mod art;
mod edit;
mod gpu;
mod gpulog;
mod pics;
mod render;
mod script;
mod texels;
mod util;
mod why;
mod window;

pub use app::*;
pub use nivos_core::nav::{Circle, Nav};
pub use nivos_core::*;
pub use render::{FOV, Lamp, Light, Look, Pet, Renderer, View};
pub use util::{asset, fail};
pub use window::Window;
