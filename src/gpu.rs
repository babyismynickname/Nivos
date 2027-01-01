//! 显卡：把 SDL3 的 GPU 接口包一层。直接叫 SDL 的地方都在这里，外面用不着 unsafe。
//! 每样东西没人用了就自己还回去；显卡还在画的，SDL 会等它画完
#![allow(unsafe_code)]
use crate::util::fail;
use crate::window::Window;
use bytemuck::Pod;
use nivos_core::{Instance, Vertex};
use sdl3_sys::everything::*;
use std::ptr::{null, null_mut};
use std::rc::Rc;

pub use sdl3_sys::gpu::SDL_GPUTextureFormat as Format;

struct Dev {
    ptr: *mut SDL_GPUDevice,
    /// 窗口要比显卡晚关
    win: Option<Window>,
}
impl Drop for Dev {
    fn drop(&mut self) {
        // SAFETY: ptr 是建出来的那个，最后一份引用没了才到这里
        unsafe {
            SDL_WaitForGPUIdle(self.ptr);
            if let Some(w) = &self.win {
                SDL_ReleaseWindowFromGPUDevice(self.ptr, w.ptr());
            }
            SDL_DestroyGPUDevice(self.ptr);
        }
    }
}

/// 显卡上的一样东西
pub struct Held<T> {
    ptr: *mut T,
    dev: Rc<Dev>,
    /// 怎么还回去；窗口的画面不是我们建的，不用还
    release: Option<unsafe extern "C" fn(*mut SDL_GPUDevice, *mut T)>,
}
impl<T> Drop for Held<T> {
    fn drop(&mut self) {
        if let Some(release) = self.release {
            // SAFETY: ptr 是用这个 dev 建的，只还这一次
            unsafe { release(self.dev.ptr, self.ptr) }
        }
    }
}
pub type Texture = Rc<Held<SDL_GPUTexture>>;
pub type Sampler = Rc<Held<SDL_GPUSampler>>;
pub type Pipeline = Rc<Held<SDL_GPUGraphicsPipeline>>;
pub type Buffer = Rc<Held<SDL_GPUBuffer>>;

/// 内存和显卡之间搬东西用的
pub struct Transfer {
    held: Held<SDL_GPUTransferBuffer>,
    size: usize,
}

#[derive(Clone)]
pub struct Device(Rc<Dev>);

#[derive(Clone, Copy, PartialEq)]
pub enum Cull {
    Back,
    Front,
    None,
}
/// 顶点怎么读：场景（带摆在哪的）、角色、整个画面一张
#[derive(Clone, Copy, PartialEq)]
pub enum Layout {
    Scene,
    Pet,
    Screen,
}
/// 一条管线的样子
pub struct Spec<'a> {
    pub vert: &'a [u8],
    pub frag: &'a [u8],
    pub vert_uniforms: u32,
    pub frag_textures: u32,
    pub frag_uniforms: u32,
    pub cull: Cull,
    pub layout: Layout,
    /// 画到几张什么格式的画布上；0 张就是只画深度
    pub colors: (u32, Format),
    pub blend: bool,
}
pub struct SamplerSpec {
    pub smooth: bool,
    pub mips: bool,
    pub repeat: bool,
    pub aniso: f32,
    pub compare: bool,
}

/// 画之前画布怎么办
#[derive(Clone, Copy)]
pub enum Load {
    Clear([f32; 4]),
    Whatever,
}
pub struct Color<'a> {
    pub texture: &'a Texture,
    pub load: Load,
    pub cycle: bool,
}
/// 画面的一块，点数
#[derive(Clone, Copy)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

pub const DEPTH: Format = Format::D32_FLOAT;

fn len(n: usize) -> u32 {
    u32::try_from(n).unwrap_or_else(|_| fail("要交给显卡的东西太大了"))
}

impl Device {
    pub fn new(win: Option<&Window>, debug: bool) -> Device {
        // SAFETY: 参数都是合法的常量；回来的指针查过
        let ptr = unsafe { SDL_CreateGPUDevice(SDL_GPU_SHADERFORMAT_DXIL, debug, null()) };
        if ptr.is_null() {
            fail("显卡打不开，需要支持 DirectX 12 的显卡和驱动");
        }
        // SAFETY: ptr 刚建好，窗口还开着
        if let Some(w) = win
            && !unsafe { SDL_ClaimWindowForGPUDevice(ptr, w.ptr()) }
        {
            fail("窗口接不上显卡");
        }
        Device(Rc::new(Dev { ptr, win: win.cloned() }))
    }
    /// 窗口画面的格式
    pub fn screen_format(&self) -> Option<Format> {
        // SAFETY: 窗口已经接在这个显卡上
        self.0.win.as_ref().map(|w| unsafe { SDL_GetGPUSwapchainTextureFormat(self.0.ptr, w.ptr()) })
    }
    fn hold<T>(&self, ptr: *mut T, what: &str, release: unsafe extern "C" fn(*mut SDL_GPUDevice, *mut T)) -> Held<T> {
        if ptr.is_null() {
            fail(&format!("显卡资源建不出来：{what}"));
        }
        Held { ptr, dev: self.0.clone(), release: Some(release) }
    }

    fn shader(&self, code: &[u8], stage: SDL_GPUShaderStage, textures: u32, uniforms: u32) -> Held<SDL_GPUShader> {
        let c = SDL_GPUShaderCreateInfo {
            code_size: code.len(),
            code: code.as_ptr(),
            entrypoint: c"main".as_ptr(),
            format: SDL_GPU_SHADERFORMAT_DXIL,
            stage,
            num_samplers: textures,
            num_uniform_buffers: uniforms,
            ..Default::default()
        };
        // SAFETY: c 里的指针在这次调用里都有效
        self.hold(unsafe { SDL_CreateGPUShader(self.0.ptr, &c) }, "着色器", SDL_ReleaseGPUShader)
    }
    pub fn pipeline(&self, s: &Spec) -> Pipeline {
        let vert = self.shader(s.vert, SDL_GPUShaderStage::VERTEX, 0, s.vert_uniforms);
        let frag = self.shader(s.frag, SDL_GPUShaderStage::FRAGMENT, s.frag_textures, s.frag_uniforms);
        type F = SDL_GPUVertexElementFormat;
        let at = |location, buffer_slot, format, offset: usize| SDL_GPUVertexAttribute { location, buffer_slot, format, offset: offset as u32 };
        let mut attributes = vec![
            at(0, 0, F::FLOAT3, std::mem::offset_of!(Vertex, pos)),
            at(1, 0, F::SHORT4_NORM, std::mem::offset_of!(Vertex, nrm)),
            at(2, 0, F::FLOAT2, std::mem::offset_of!(Vertex, uv)),
        ];
        let slot = |slot, pitch: usize, input_rate| SDL_GPUVertexBufferDescription { slot, pitch: pitch as u32, input_rate, instance_step_rate: 0 };
        let mut buffers = vec![slot(0, size_of::<Vertex>(), SDL_GPUVertexInputRate::VERTEX)];
        match s.layout {
            Layout::Scene => {
                attributes.push(at(3, 0, F::HALF4, std::mem::offset_of!(Vertex, col)));
                attributes.extend((0..4).map(|i| at(4 + i, 1, F::FLOAT4, i as usize * 16)));
                buffers.push(slot(1, size_of::<Instance>(), SDL_GPUVertexInputRate::INSTANCE));
            }
            Layout::Pet => {}
            Layout::Screen => {
                attributes.clear();
                buffers.clear();
            }
        }
        let mut color = SDL_GPUColorTargetDescription { format: s.colors.1, ..Default::default() };
        if s.blend {
            let b = &mut color.blend_state;
            b.enable_blend = true;
            b.src_color_blendfactor = SDL_GPUBlendFactor::SRC_ALPHA;
            b.dst_color_blendfactor = SDL_GPUBlendFactor::ONE_MINUS_SRC_ALPHA;
            b.src_alpha_blendfactor = SDL_GPUBlendFactor::ONE;
            b.dst_alpha_blendfactor = SDL_GPUBlendFactor::ONE_MINUS_SRC_ALPHA;
            b.color_blend_op = SDL_GPUBlendOp::ADD;
            b.alpha_blend_op = SDL_GPUBlendOp::ADD;
        }
        let colors = vec![color; s.colors.0 as usize];
        let mut p = SDL_GPUGraphicsPipelineCreateInfo {
            vertex_shader: vert.ptr,
            fragment_shader: frag.ptr,
            vertex_input_state: SDL_GPUVertexInputState {
                vertex_buffer_descriptions: buffers.as_ptr(),
                num_vertex_buffers: buffers.len() as u32,
                vertex_attributes: attributes.as_ptr(),
                num_vertex_attributes: attributes.len() as u32,
            },
            primitive_type: SDL_GPUPrimitiveType::TRIANGLELIST,
            ..Default::default()
        };
        p.rasterizer_state.cull_mode = match s.cull {
            Cull::Back => SDL_GPUCullMode::BACK,
            Cull::Front => SDL_GPUCullMode::FRONT,
            Cull::None => SDL_GPUCullMode::NONE,
        };
        p.rasterizer_state.front_face = SDL_GPUFrontFace::COUNTER_CLOCKWISE;
        p.rasterizer_state.enable_depth_clip = true;
        p.target_info.color_target_descriptions = colors.as_ptr();
        p.target_info.num_color_targets = s.colors.0;
        if s.layout != Layout::Screen {
            p.target_info.has_depth_stencil_target = true;
            p.target_info.depth_stencil_format = DEPTH;
            p.depth_stencil_state.enable_depth_test = true;
            p.depth_stencil_state.enable_depth_write = !s.blend;
            p.depth_stencil_state.compare_op = SDL_GPUCompareOp::LESS_OR_EQUAL;
        }
        // SAFETY: p 指着的着色器和几个数组都活到这次调用之后
        Rc::new(self.hold(unsafe { SDL_CreateGPUGraphicsPipeline(self.0.ptr, &p) }, "管线", SDL_ReleaseGPUGraphicsPipeline))
    }

    #[allow(clippy::too_many_arguments)] // 只在这个文件里用
    fn texture(&self, w: u32, h: u32, format: Format, levels: u32, usage: SDL_GPUTextureUsageFlags, props: SDL_PropertiesID, what: &str) -> Texture {
        self.texture_of(SDL_GPUTextureType::_2D, [w, h, 1], format, levels, usage, props, what)
    }
    #[allow(clippy::too_many_arguments)]
    fn texture_of(
        &self,
        kind: SDL_GPUTextureType,
        [w, h, d]: [u32; 3],
        format: Format,
        levels: u32,
        usage: SDL_GPUTextureUsageFlags,
        props: SDL_PropertiesID,
        what: &str,
    ) -> Texture {
        let c = SDL_GPUTextureCreateInfo {
            r#type: kind,
            format,
            usage,
            width: w,
            height: h,
            layer_count_or_depth: d,
            num_levels: levels,
            props,
            ..Default::default()
        };
        // SAFETY: c 在这次调用里有效
        Rc::new(self.hold(unsafe { SDL_CreateGPUTexture(self.0.ptr, &c) }, what, SDL_ReleaseGPUTexture))
    }
    /// 能画上去、又能当贴图读的画布
    pub fn target(&self, w: u32, h: u32, format: Format) -> Texture {
        self.target_cleared(w, h, format, [0.; 4])
    }
    /// clear：每次用什么颜色清。先说好，清得快一些；深度总是清成 1
    pub fn target_cleared(&self, w: u32, h: u32, format: Format, clear: [f32; 4]) -> Texture {
        let [r, g, b, a] = clear;
        // SAFETY: 名字都是常量，props 刚建好
        let props = unsafe {
            let props = SDL_CreateProperties();
            if format == DEPTH {
                SDL_SetFloatProperty(props, SDL_PROP_GPU_TEXTURE_CREATE_D3D12_CLEAR_DEPTH_FLOAT, 1.);
            } else {
                SDL_SetFloatProperty(props, SDL_PROP_GPU_TEXTURE_CREATE_D3D12_CLEAR_R_FLOAT, r);
                SDL_SetFloatProperty(props, SDL_PROP_GPU_TEXTURE_CREATE_D3D12_CLEAR_G_FLOAT, g);
                SDL_SetFloatProperty(props, SDL_PROP_GPU_TEXTURE_CREATE_D3D12_CLEAR_B_FLOAT, b);
                SDL_SetFloatProperty(props, SDL_PROP_GPU_TEXTURE_CREATE_D3D12_CLEAR_A_FLOAT, a);
            }
            props
        };
        let to = if format == DEPTH { SDL_GPU_TEXTUREUSAGE_DEPTH_STENCIL_TARGET } else { SDL_GPU_TEXTUREUSAGE_COLOR_TARGET };
        let t = self.texture(w, h, format, 1, SDL_GPU_TEXTUREUSAGE_SAMPLER | to, props, "画布");
        // SAFETY: 是上面建的，用完还回去
        unsafe { SDL_DestroyProperties(props) };
        t
    }
    /// 传一张图，一个点四个字节；mips：再做一套缩小版，缩到短的一边只剩一个点为止（再缩下去 SDL 画不出来，那几级是空的）
    pub fn image(&self, cmd: &mut Commands, w: u32, h: u32, px: &[u8], mips: bool) -> Texture {
        let levels = if mips { 32 - w.min(h).leading_zeros() } else { 1 };
        let usage = if levels > 1 { SDL_GPU_TEXTUREUSAGE_SAMPLER | SDL_GPU_TEXTUREUSAGE_COLOR_TARGET } else { SDL_GPU_TEXTUREUSAGE_SAMPLER };
        let t = self.texture(w, h, Format::R8G8B8A8_UNORM_SRGB, levels, usage, SDL_PropertiesID(0), "贴图");
        self.fill(cmd, &t, [w, h, 1], 4, px);
        if levels > 1 {
            // SAFETY: 贴图建的时候开了 COLOR_TARGET，不在哪一趟里面
            unsafe { SDL_GenerateMipmapsForGPUTexture(cmd.ptr, t.ptr) };
        }
        t
    }
    /// 立体的图，一个点四个半精度的数。先排 x，再排 y，最后排 z
    pub fn volume(&self, cmd: &mut Commands, size: [u32; 3], data: &[u16]) -> Texture {
        let t = self.texture_of(SDL_GPUTextureType::_3D, size, Format::R16G16B16A16_FLOAT, 1, SDL_GPU_TEXTUREUSAGE_SAMPLER, SDL_PropertiesID(0), "立体图");
        self.fill(cmd, &t, size, 8, bytemuck::cast_slice(data));
        t
    }
    /// 整张传过去，bytes：一个点几个字节
    fn fill(&self, cmd: &mut Commands, t: &Texture, [w, h, d]: [u32; 3], bytes: usize, data: &[u8]) {
        assert!(data.len() >= w as usize * h as usize * d as usize * bytes);
        let up = self.transfer(data.len(), true);
        up.write(false, |to| to.copy_from_slice(data));
        let from = SDL_GPUTextureTransferInfo { transfer_buffer: up.held.ptr, offset: 0, pixels_per_row: w, rows_per_layer: h };
        let to = SDL_GPUTextureRegion { texture: t.ptr, w, h, d, ..Default::default() };
        // SAFETY: 缓冲够大（上面查过），两样都是这个显卡的
        cmd.copy(|pass| unsafe { SDL_UploadToGPUTexture(pass, &from, &to, false) });
    }
    pub fn sampler(&self, s: SamplerSpec) -> Sampler {
        let filter = if s.smooth { SDL_GPUFilter::LINEAR } else { SDL_GPUFilter::NEAREST };
        let edge = if s.repeat { SDL_GPUSamplerAddressMode::REPEAT } else { SDL_GPUSamplerAddressMode::CLAMP_TO_EDGE };
        let c = SDL_GPUSamplerCreateInfo {
            min_filter: filter,
            mag_filter: filter,
            mipmap_mode: if s.mips { SDL_GPUSamplerMipmapMode::LINEAR } else { SDL_GPUSamplerMipmapMode::NEAREST },
            address_mode_u: edge,
            address_mode_v: edge,
            address_mode_w: edge,
            max_lod: if s.mips { 1000. } else { 0. },
            enable_anisotropy: s.aniso > 1.,
            max_anisotropy: s.aniso,
            enable_compare: s.compare,
            compare_op: if s.compare { SDL_GPUCompareOp::LESS_OR_EQUAL } else { SDL_GPUCompareOp::NEVER },
            ..Default::default()
        };
        // SAFETY: c 在这次调用里有效
        Rc::new(self.hold(unsafe { SDL_CreateGPUSampler(self.0.ptr, &c) }, "取样器", SDL_ReleaseGPUSampler))
    }

    fn buffer(&self, size: usize, usage: SDL_GPUBufferUsageFlags) -> Buffer {
        let c = SDL_GPUBufferCreateInfo { usage, size: len(size), ..Default::default() };
        // SAFETY: c 在这次调用里有效
        Rc::new(self.hold(unsafe { SDL_CreateGPUBuffer(self.0.ptr, &c) }, "网格", SDL_ReleaseGPUBuffer))
    }
    /// 每帧重写的顶点
    pub fn vertices(&self, size: usize) -> Buffer {
        self.buffer(size, SDL_GPU_BUFFERUSAGE_VERTEX)
    }
    /// 一次传好、不再变的顶点或者编号
    pub fn filled<T: Pod>(&self, cmd: &mut Commands, data: &[T], index: bool) -> Buffer {
        let data: &[u8] = bytemuck::cast_slice(data);
        let b = self.buffer(data.len(), if index { SDL_GPU_BUFFERUSAGE_INDEX } else { SDL_GPU_BUFFERUSAGE_VERTEX });
        let up = self.transfer(data.len(), true);
        up.write(false, |to| to.copy_from_slice(data));
        cmd.upload(&up, &b, false);
        b
    }
    pub fn transfer(&self, size: usize, up: bool) -> Transfer {
        let usage = if up { SDL_GPUTransferBufferUsage::UPLOAD } else { SDL_GPUTransferBufferUsage::DOWNLOAD };
        let c = SDL_GPUTransferBufferCreateInfo { usage, size: len(size), ..Default::default() };
        // SAFETY: c 在这次调用里有效
        let ptr = unsafe { SDL_CreateGPUTransferBuffer(self.0.ptr, &c) };
        Transfer { held: self.hold(ptr, "搬东西用的缓冲", SDL_ReleaseGPUTransferBuffer), size }
    }

    pub fn commands(&self) -> Commands {
        // SAFETY: 显卡开着；回来的指针查过
        let ptr = unsafe { SDL_AcquireGPUCommandBuffer(self.0.ptr) };
        if ptr.is_null() {
            fail("显卡没有响应");
        }
        Commands { ptr, dev: self.0.clone() }
    }
}

impl Transfer {
    fn map(&self, cycle: bool) -> *mut u8 {
        // SAFETY: 缓冲是这个显卡的，没有重复打开：map 只在 read、write 里用，用完就关
        let p = unsafe { SDL_MapGPUTransferBuffer(self.held.dev.ptr, self.held.ptr, cycle) };
        if p.is_null() {
            fail("显卡的内存打不开");
        }
        p.cast()
    }
    fn unmap(&self) {
        // SAFETY: 和 map 成对
        unsafe { SDL_UnmapGPUTransferBuffer(self.held.dev.ptr, self.held.ptr) }
    }
    pub fn write(&self, cycle: bool, f: impl FnOnce(&mut [u8])) {
        let p = self.map(cycle);
        // SAFETY: 打开的这块正好 size 个字节，关上之前只有这一个引用
        f(unsafe { std::slice::from_raw_parts_mut(p, self.size) });
        self.unmap();
    }
    /// 要等显卡搬完了再读
    pub fn read<R>(&self, f: impl FnOnce(&[u8]) -> R) -> R {
        let p = self.map(false);
        // SAFETY: 同上，只读
        let r = f(unsafe { std::slice::from_raw_parts(p, self.size) });
        self.unmap();
        r
    }
}

/// 一批要显卡做的事。扔掉的时候交上去
pub struct Commands {
    ptr: *mut SDL_GPUCommandBuffer,
    dev: Rc<Dev>,
}
impl Drop for Commands {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: 只交这一次；submit_wait 交过的会清成空的
            unsafe { SDL_SubmitGPUCommandBuffer(self.ptr) };
        }
    }
}
impl Commands {
    pub fn submit(self) {}
    /// 交上去，等显卡做完。during：刚交上去、还没开始等的时候叫一次
    pub fn submit_then(mut self, during: impl FnOnce()) {
        let ptr = std::mem::replace(&mut self.ptr, null_mut());
        // SAFETY: 只交这一次；fence 查过、只还一次
        unsafe {
            let fence = SDL_SubmitGPUCommandBufferAndAcquireFence(ptr);
            during();
            if fence.is_null() {
                fail("显卡没有响应");
            }
            SDL_WaitForGPUFences(self.dev.ptr, true, &fence, 1);
            SDL_ReleaseGPUFence(self.dev.ptr, fence);
        }
    }
    pub fn submit_wait(self) {
        self.submit_then(|| {});
    }

    fn copy(&mut self, f: impl FnOnce(*mut SDL_GPUCopyPass)) {
        // SAFETY: &mut self 保证现在没有别的一趟开着
        unsafe {
            let pass = SDL_BeginGPUCopyPass(self.ptr);
            f(pass);
            SDL_EndGPUCopyPass(pass);
        }
    }
    /// 整块传过去，两边一样大
    pub fn upload(&mut self, from: &Transfer, to: &Buffer, cycle: bool) {
        let s = SDL_GPUTransferBufferLocation { transfer_buffer: from.held.ptr, offset: 0 };
        let d = SDL_GPUBufferRegion { buffer: to.ptr, offset: 0, size: len(from.size) };
        // SAFETY: 两样都是这个显卡的，还没还回去
        self.copy(|pass| unsafe { SDL_UploadToGPUBuffer(pass, &s, &d, cycle) });
    }
    /// 把画布上的一块读回来，bytes：一个点几个字节
    pub fn download(&mut self, from: &Texture, r: Region, bytes: usize) -> Transfer {
        let back = Device(self.dev.clone()).transfer(r.w as usize * r.h as usize * bytes, false);
        let s = SDL_GPUTextureRegion { texture: from.ptr, x: r.x, y: r.y, w: r.w, h: r.h, d: 1, ..Default::default() };
        let d = SDL_GPUTextureTransferInfo { transfer_buffer: back.held.ptr, offset: 0, pixels_per_row: r.w, rows_per_layer: r.h };
        // SAFETY: 缓冲按这一块的大小建的
        self.copy(|pass| unsafe { SDL_DownloadFromGPUTexture(pass, &s, &d) });
        back
    }
    /// 等窗口的下一张画面。最小化时没有
    pub fn screen(&mut self) -> Option<(Texture, u32, u32)> {
        let win = self.dev.win.as_ref()?;
        let (mut t, mut w, mut h) = (null_mut(), 0, 0);
        // SAFETY: 窗口接在这个显卡上，三个输出都有地方放
        if !unsafe { SDL_WaitAndAcquireGPUSwapchainTexture(self.ptr, win.ptr(), &mut t, &mut w, &mut h) } {
            fail("画面显示不了");
        }
        (!t.is_null() && w > 0 && h > 0).then(|| (Rc::new(Held { ptr: t, dev: self.dev.clone(), release: None }), w, h))
    }

    /// 开始画一趟。depth 后面那个：真是先清干净，假是接着上一趟画的深浅
    pub fn draw(&mut self, colors: &[Color], depth: Option<(&Texture, bool)>) -> Pass<'_> {
        let colors: Vec<SDL_GPUColorTargetInfo> = colors
            .iter()
            .map(|c| {
                let (load_op, [r, g, b, a]) = match c.load {
                    Load::Clear(c) => (SDL_GPULoadOp::CLEAR, c),
                    Load::Whatever => (SDL_GPULoadOp::DONT_CARE, [0.; 4]),
                };
                SDL_GPUColorTargetInfo {
                    texture: c.texture.ptr,
                    clear_color: SDL_FColor { r, g, b, a },
                    load_op,
                    store_op: SDL_GPUStoreOp::STORE,
                    cycle: c.cycle,
                    ..Default::default()
                }
            })
            .collect();
        let depth = depth.map(|(t, fresh)| SDL_GPUDepthStencilTargetInfo {
            texture: t.ptr,
            clear_depth: 1.,
            load_op: if fresh { SDL_GPULoadOp::CLEAR } else { SDL_GPULoadOp::LOAD },
            store_op: SDL_GPUStoreOp::STORE,
            stencil_load_op: SDL_GPULoadOp::DONT_CARE,
            stencil_store_op: SDL_GPUStoreOp::DONT_CARE,
            cycle: fresh,
            ..Default::default()
        });
        let d = depth.as_ref().map_or(null(), |d| d as *const _);
        // SAFETY: 画布都还在；&mut self 保证现在没有别的一趟开着
        let ptr = unsafe { SDL_BeginGPURenderPass(self.ptr, if colors.is_empty() { null() } else { colors.as_ptr() }, colors.len() as u32, d) };
        if ptr.is_null() {
            fail("显卡没有响应");
        }
        Pass { ptr, cmd: self }
    }
}

/// 正在画的一趟。扔掉就是画完了。交给着色器的数（uniform）留在这批事里，下一趟还在
pub struct Pass<'a> {
    ptr: *mut SDL_GPURenderPass,
    cmd: &'a mut Commands,
}
impl Drop for Pass<'_> {
    fn drop(&mut self) {
        // SAFETY: 和 draw 里开始的那次成对
        unsafe { SDL_EndGPURenderPass(self.ptr) }
    }
}
// SAFETY（下面每一个）：这一趟还开着，交进来的东西都还活着，SDL 自己记着引用
impl Pass<'_> {
    pub fn pipeline(&mut self, p: &Pipeline) {
        unsafe { SDL_BindGPUGraphicsPipeline(self.ptr, p.ptr) }
    }
    pub fn textures(&mut self, all: &[(&Texture, &Sampler)]) {
        let b: Vec<_> = all.iter().map(|(t, s)| SDL_GPUTextureSamplerBinding { texture: t.ptr, sampler: s.ptr }).collect();
        unsafe { SDL_BindGPUFragmentSamplers(self.ptr, 0, b.as_ptr(), b.len() as u32) }
    }
    /// 顶点、每处摆在哪、编号
    pub fn mesh(&mut self, vertices: &Buffer, instances: &Buffer, indices: &Buffer) {
        let b = [vertices, instances].map(|b| SDL_GPUBufferBinding { buffer: b.ptr, offset: 0 });
        let i = SDL_GPUBufferBinding { buffer: indices.ptr, offset: 0 };
        unsafe {
            SDL_BindGPUVertexBuffers(self.ptr, 0, b.as_ptr(), 2);
            SDL_BindGPUIndexBuffer(self.ptr, &i, SDL_GPUIndexElementSize::_32BIT);
        }
    }
    pub fn vert<T: Pod>(&mut self, slot: u32, data: &T) {
        let b = bytemuck::bytes_of(data);
        unsafe { SDL_PushGPUVertexUniformData(self.cmd.ptr, slot, b.as_ptr().cast(), b.len() as u32) }
    }
    pub fn frag<T: Pod>(&mut self, slot: u32, data: &T) {
        let b = bytemuck::bytes_of(data);
        unsafe { SDL_PushGPUFragmentUniformData(self.cmd.ptr, slot, b.as_ptr().cast(), b.len() as u32) }
    }
    pub fn triangles(&mut self, count: u32) {
        unsafe { SDL_DrawGPUPrimitives(self.ptr, count, 1, 0, 0) }
    }
    pub fn indexed(&mut self, count: u32, instances: u32, first: u32, offset: u32, first_instance: u32) {
        unsafe { SDL_DrawGPUIndexedPrimitives(self.ptr, count, instances, first, offset as i32, first_instance) }
    }
}
