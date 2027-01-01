//! Nivos：给 AI agent 和人一起做游戏用的小引擎。游戏实现 App，引擎把它跑起来

mod art;
mod bake;
mod edit;
mod gpu;
mod gpulog;
mod grass;
mod pics;
mod render;
mod run;
mod script;
mod texels;
mod util;
mod why;
mod window;

pub use nivos_core::*;
pub use render::{Lamp, Light, Look, Pet, Renderer};
pub use run::{Args, run, start};
pub use util::{asset, fail};
pub use window::Window;
