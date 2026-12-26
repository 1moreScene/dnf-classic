//! 无 Vulkan 适配器时只上传逻辑画布，交给 GLES 做最近邻放大和留边。
use crate::canvas::Canvas;
use anyhow::{Context, Result, ensure};
use glow::HasContext;
use glutin::{
    config::{Api, ConfigTemplateBuilder},
    context::{ContextApi, ContextAttributesBuilder, PossiblyCurrentContext, Version},
    display::{Display, DisplayApiPreference},
    prelude::*,
    surface::{Surface, SurfaceAttributesBuilder, WindowSurface},
};
use std::sync::Arc;
use winit::{
    raw_window_handle::{HasDisplayHandle, HasWindowHandle},
    window::Window,
};

pub(super) struct Presenter {
    gl: glow::Context,
    context: PossiblyCurrentContext,
    surface: Surface<WindowSurface>,
    _window: Arc<Window>,
}

impl Presenter {
    /// 持有原生窗口直至 EGL 表面释放，着色器和纹理只在当前窗口线程使用。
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
                in highp vec2 uv;
                uniform sampler2D frame;
                out vec4 color;
                // 逻辑画布是小端 0x00RRGGBB，输出不透明颜色。
                void main() { color = vec4(texture(frame,uv).bgr, 1.0); }",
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
                gl.tex_parameter_i32(glow::TEXTURE_2D, key, glow::NEAREST as i32);
            }
            gl.tex_storage_2d(
                glow::TEXTURE_2D,
                1,
                glow::RGBA8,
                canvas.width as i32,
                canvas.height as i32,
            );
            let edge = 16.0 / 255.0;
            gl.clear_color(edge, edge, edge, 1.0);
            ensure!(gl.get_error() == glow::NO_ERROR, "GLES 画布初始化失败");
            eprintln!(
                "renderer=GLES adapter={}",
                gl.get_parameter_string(glow::RENDERER)
            );
            Ok(Self {
                gl,
                context,
                surface,
                _window: window,
            })
        }
    }

    /// 上传一份原画布。屏幕视口和触摸逻辑使用相同的整数边界。
    pub(super) fn present(
        &self,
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
            gl.viewport(left as i32, (height - top - h) as i32, w as i32, h as i32);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
        self.surface.swap_buffers(&self.context)?;
        Ok([1, canvas.width * canvas.height])
    }
}

impl Drop for Presenter {
    /// 原生窗口销毁前解绑线程上下文，随上下文释放私有纹理和程序。
    fn drop(&mut self) {
        let _ = self.context.make_not_current_in_place();
    }
}
