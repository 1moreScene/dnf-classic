//! 无 Vulkan 适配器时只上传逻辑画布，交给 GLES 做双线性放大和留边。
use crate::canvas::Canvas;
use anyhow::{Context, Result, ensure};
use glow::HasContext;
#[cfg(target_os = "android")]
use glutin::{
    config::{Api, ConfigTemplateBuilder},
    context::{ContextApi, ContextAttributesBuilder, PossiblyCurrentContext, Version},
    display::{Display, DisplayApiPreference},
    prelude::*,
    surface::{Surface, SurfaceAttributesBuilder, WindowSurface},
};
#[cfg(target_os = "android")]
use std::sync::Arc;
#[cfg(target_os = "android")]
use winit::{
    raw_window_handle::{HasDisplayHandle, HasWindowHandle},
    window::Window,
};

pub(super) struct Presenter {
    #[cfg(target_env = "ohos")]
    egl: super::ohos::Egl,
    gl: glow::Context,
    text_size: glow::UniformLocation,
    text_rows: i32,
    text_revision: Option<u64>,
    #[cfg(target_os = "android")]
    context: PossiblyCurrentContext,
    #[cfg(target_os = "android")]
    surface: Surface<WindowSurface>,
    #[cfg(target_os = "android")]
    _window: Arc<Window>,
}

impl Presenter {
    /// 持有原生窗口直至 EGL 表面释放，着色器和纹理只在当前窗口线程使用。
    #[cfg(target_os = "android")]
    pub(super) fn open(window: Arc<Window>, canvas: &Canvas) -> Result<Self> {
        let handle = window.window_handle()?.as_raw();
        let size = window.inner_size();
        let template = ConfigTemplateBuilder::new().with_api(Api::GLES3).build();
        let attrs = ContextAttributesBuilder::new()
            .with_context_api(ContextApi::Gles(Some(Version::new(3, 0))))
            .build(Some(handle));
        let target = SurfaceAttributesBuilder::<WindowSurface>::new().build(
            handle,
            size.width.try_into()?,
            size.height.try_into()?,
        );
        // SAFETY: 所有原生句柄属于同一有效窗口，GL 函数在 make_current 后加载。
        unsafe {
            let display =
                Display::new(window.display_handle()?.as_raw(), DisplayApiPreference::Egl)?;
            let config = display
                .find_configs(template)?
                .next()
                .context("无 GLES 3 配置")?;
            let context = display.create_context(&config, &attrs)?;
            let surface = display.create_window_surface(&config, &target)?;
            let context = context.make_current(&surface)?;
            let gl =
                glow::Context::from_loader_function_cstr(|name| display.get_proc_address(name));
            Self::initialize(gl, canvas, context, surface, window)
        }
    }

    /// 鸿蒙的 NativeWindow 由 XComponent 提供，和 Android 共用纹理、着色器及呈现路径。
    #[cfg(target_env = "ohos")]
    pub(super) fn from_surface(id: u64, canvas: &Canvas) -> Result<Self> {
        let egl = super::ohos::Egl::open(id)?;
        let gl = egl.gl();
        Self::initialize(gl, canvas, egl)
    }

    /// 当前线程已绑定对应的 EGL 上下文，只在此处创建公共画布和文字资源。
    fn initialize(
        gl: glow::Context,
        canvas: &Canvas,
        #[cfg(target_os = "android")] context: PossiblyCurrentContext,
        #[cfg(target_os = "android")] surface: Surface<WindowSurface>,
        #[cfg(target_os = "android")] window: Arc<Window>,
        #[cfg(target_env = "ohos")] egl: super::ohos::Egl,
    ) -> Result<Self> {
        // SAFETY: 所有 GL 调用均在创建并持有上下文的同一线程执行。
        unsafe {
            let program = gl.create_program().map_err(anyhow::Error::msg)?;
            for (kind, text) in [
                (
                    glow::VERTEX_SHADER,
                    "#version 300 es
                out highp vec2 uv;
                // 全屏三角形的上边对应原画布第零行。
                void main() {
                    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
                    uv = vec2(p.x, 1.0-p.y);
                    gl_Position = vec4(p*2.0-1.0,0.0,1.0);
                }",
                ),
                (
                    glow::FRAGMENT_SHADER,
                    "#version 300 es
                precision highp float;
                precision highp int;
                in highp vec2 uv;
                uniform sampler2D frame;
                uniform highp usampler2D letters;
                uniform ivec2 physical;
                out vec4 color;
                // 文字按实际像素读取，独立于场景纹理的双线性过滤。
                void main() {
                    ivec2 p=clamp(ivec2(uv*vec2(physical)),ivec2(0),physical-1);
                    int slot=p.y/32*((physical.x+31)/32)+p.x/32;
                    int row=int(texelFetch(letters,ivec2(slot%1024,slot/1024),0).r);
                    vec3 bg=texture(frame,uv).bgr;
                    if(row!=0){
                        highp uint v=texelFetch(letters,ivec2((p.y%32)*32+p.x%32,row),0).r;
                        vec4 fg=vec4((uvec4(v)>>uvec4(0u,8u,16u,24u))&uvec4(255u))/255.;
                        bg=fg.rgb+bg*(1.-fg.a);
                    }
                    color=vec4(bg,1.);
                }",
                ),
            ] {
                let shader = gl.create_shader(kind).map_err(anyhow::Error::msg)?;
                gl.shader_source(shader, text);
                gl.compile_shader(shader);
                ensure!(
                    gl.get_shader_compile_status(shader),
                    "{}",
                    gl.get_shader_info_log(shader)
                );
                gl.attach_shader(program, shader);
                gl.delete_shader(shader);
            }
            gl.link_program(program);
            ensure!(
                gl.get_program_link_status(program),
                "{}",
                gl.get_program_info_log(program)
            );
            gl.use_program(Some(program));
            let texture = gl.create_texture().map_err(anyhow::Error::msg)?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            for key in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, key, glow::LINEAR as i32);
            }
            for key in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, key, glow::CLAMP_TO_EDGE as i32);
            }
            gl.tex_storage_2d(
                glow::TEXTURE_2D,
                1,
                glow::RGBA8,
                canvas.width as i32,
                canvas.height as i32,
            );
            let text_size = gl
                .get_uniform_location(program, "physical")
                .context("缺少文字尺寸")?;
            gl.uniform_1_i32(gl.get_uniform_location(program, "letters").as_ref(), 1);
            gl.active_texture(glow::TEXTURE1);
            let text = gl.create_texture().map_err(anyhow::Error::msg)?;
            gl.bind_texture(glow::TEXTURE_2D, Some(text));
            for key in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, key, glow::NEAREST as i32);
            }
            gl.active_texture(glow::TEXTURE0);
            let edge = 16.0 / 255.0;
            gl.clear_color(edge, edge, edge, 1.0);
            ensure!(gl.get_error() == glow::NO_ERROR, "GLES 画布初始化失败");
            eprintln!(
                "renderer=GLES adapter={}",
                gl.get_parameter_string(glow::RENDERER)
            );
            Ok(Self {
                #[cfg(target_env = "ohos")]
                egl,
                gl,
                text_size,
                text_rows: 0,
                text_revision: None,
                #[cfg(target_os = "android")]
                context,
                #[cfg(target_os = "android")]
                surface,
                #[cfg(target_os = "android")]
                _window: window,
            })
        }
    }

    /// 上传一份原画布。屏幕视口和触摸逻辑使用相同的整数边界。
    pub(super) fn present(
        &mut self,
        canvas: &Canvas,
        width: usize,
        height: usize,
    ) -> Result<[usize; 2]> {
        let [left, top, w, h] = canvas.viewport(width, height).context("空视口")?;
        let gl = &self.gl;
        // SAFETY: 当前上下文由本对象独占，源切片完整覆盖本帧矩形。
        unsafe {
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                canvas.width as i32,
                canvas.height as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(bytemuck::cast_slice(&canvas.pixels))),
            );
            // 仅上传当前使用的文字块。纹理容量增长时才重新分配。
            if self.text_revision != Some(canvas.text_revision()) {
                let words = canvas.text_pixels();
                let rows = (words.len() / 1024) as i32;
                gl.active_texture(glow::TEXTURE1);
                if self.text_rows < rows {
                    self.text_rows = rows;
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::R32UI as i32,
                        1024,
                        rows,
                        0,
                        glow::RED_INTEGER,
                        glow::UNSIGNED_INT,
                        glow::PixelUnpackData::Slice(None),
                    );
                }
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    1024,
                    rows,
                    glow::RED_INTEGER,
                    glow::UNSIGNED_INT,
                    glow::PixelUnpackData::Slice(Some(bytemuck::cast_slice(words))),
                );
                self.text_revision = Some(canvas.text_revision());
                gl.active_texture(glow::TEXTURE0);
            }
            gl.uniform_2_i32(Some(&self.text_size), w as i32, h as i32);
            gl.viewport(left as i32, (height - top - h) as i32, w as i32, h as i32);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
        #[cfg(target_os = "android")]
        self.surface.swap_buffers(&self.context)?;
        #[cfg(target_env = "ohos")]
        self.egl.swap()?;
        Ok([1, canvas.width * canvas.height])
    }
}

#[cfg(target_os = "android")]
impl Drop for Presenter {
    /// 原生窗口销毁前解绑线程上下文，随上下文释放私有纹理和程序。
    fn drop(&mut self) {
        let _ = self.context.make_not_current_in_place();
    }
}
