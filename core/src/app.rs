//! 游戏和引擎之间说好的：游戏要实现什么、每帧交出什么。不碰显卡，网页版、服务器也用这一份
use crate::math::*;
use crate::nav::Nav;
use crate::scene::*;
use std::f32::consts::PI;

/// 镜头上下能看多宽
pub const FOV: f32 = 28. * PI / 180.;

/// 每帧画面要的东西，游戏填好交给 Renderer
#[derive(Clone, Default)]
pub struct View {
    pub time: f64,
    /// 镜头在哪、对准哪
    pub eye: V3,
    pub target: V3,
    /// 飘的小片围着这一点循环出现
    pub center: V3,
    /// 影子范围的中心
    pub sun_at: V3,
    /// 镜头拉远了多少，0 到 1：影子范围和景深跟着变
    pub wide: f32,
    /// 镜头到对准点的距离
    pub focus: f32,
    /// 「可切」的墙切到多高
    pub cut: f32,
    /// 角色在哪、朝哪
    pub pet_pos: V3,
    pub pet_yaw: f32,
    /// 落点在哪、出现了多久；不画就是空的
    pub mark: Option<(V3, f32)>,
}

/// 游戏要实现的几件事。位置都是米，x 向东、z 向南。要查场景的，场景会一起交过来
pub trait App {
    /// 把角色直接放到某处
    fn place(&mut self, x: f32, z: f32);
    /// 走去这里
    fn go_to(&mut self, x: f32, z: f32);
    /// 点了画面上的一点：u 向右、v 向下，都是 0 到 1
    fn click(&mut self, scene: &Scene, u: f32, v: f32, aspect: f32);
    /// 是不是按着鼠标一直跟着走
    fn hold(&mut self, on: bool);
    /// 转到某个朝向
    fn face(&mut self, yaw: f32);
    /// snap：直接到位，不要过渡（刚打开、截图时用）。场景里会开会关、会消失的东西在这里改
    fn step(&mut self, scene: &mut Scene, t: f64, dt: f32, snap: bool);
    fn moving(&self) -> bool;
    /// 角色现在在哪
    fn at(&self) -> V3;
    /// 角色是不是卡在障碍里
    fn in_solid(&self) -> bool;
    fn view(&self) -> View;
    /// 窗口标题要改成什么；和上次一样就回空的。引擎还不会画字，要说的话先写在这里
    fn title(&mut self) -> Option<String> {
        None
    }
    /// 场景的障碍可能变过，用了寻路的在这里叫 Nav::sync
    fn sync(&mut self, _scene: &Scene) {}
    /// 抄一份自己，自检的 sharp 要拿去到处走；没有就用原来这个走，走完放回原处
    fn copy(&self) -> Option<Box<dyn App>> {
        None
    }
    /// 走路用的寻路，自检的 near 要查它；没有就不用管
    fn ground(&self) -> Option<&Nav> {
        None
    }
}
