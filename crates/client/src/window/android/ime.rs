//! NativeActivity 的输入法连接。界面线程只投递事件，编辑、校验和提交仍由游戏线程处理。
use super::with_activity;
use crate::window::mobile::{Focus, editor};
use crate::{
    canvas::Canvas,
    scene::Scene,
    window::App,
};
use anyhow::Result;
use jni::{
    JNIEnv, NativeMethod,
    objects::{JClass, JString, JValue},
    sys::{jboolean, jlong},
};
use std::sync::{
    Mutex,
    atomic::{AtomicI64, Ordering},
};
use winit::dpi::PhysicalSize;

enum Input {
    Compose(String),
    Commit(String),
    Key(String),
}

static NEXT: AtomicI64 = AtomicI64::new(1);
static EVENTS: Mutex<Vec<(i64, Input)>> = Mutex::new(Vec::new());

/// Java 字符串必须在输入法回调返回前转成持有的 UTF-8 文本，不保留 JNI 指针。
extern "system" fn on_input(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    session: jlong,
    text: JString<'_>,
    composing: jboolean,
    key: JString<'_>,
) {
    let is_key = !key.is_null();
    let value = if is_key { &key } else { &text };
    let Ok(value) = env.get_string(value) else {
        return;
    };
    let input = if is_key {
        Input::Key(value.into())
    } else if composing != 0 {
        Input::Compose(value.into())
    } else {
        Input::Commit(value.into())
    };
    if let Ok(mut events) = EVENTS.lock() {
        events.push((session, input));
    }
}

/// NativeActivity 直接加载动态库，在活动自身的类加载器中注册输入回调。
pub(crate) fn register() -> Result<()> {
    with_activity(|env, activity| {
        let class = env.get_object_class(activity)?;
        env.register_native_methods(
            class,
            &[NativeMethod {
                name: "imeInput".into(),
                sig: "(JLjava/lang/String;ZLjava/lang/String;)V".into(),
                fn_ptr: on_input as *mut _,
            }],
        )
    })
}

#[derive(Default)]
pub(crate) struct Keyboard {
    session: i64,
    focus: Option<Focus>,
    point: [i32; 2],
}

impl Keyboard {
    /// 以与候选区相同的视口变换定位系统编辑视图。切换输入框立即淘汰旧连接的事件。
    pub(crate) fn update(
        &mut self,
        scene: &Scene,
        canvas: &Canvas,
        rect: Option<[i32; 4]>,
        size: PhysicalSize<u32>,
    ) -> Result<()> {
        let Some((focus, [x, y, _, h])) = editor(scene).zip(rect) else {
            self.close();
            return Ok(());
        };
        let Some([left, top, width, height]) =
            canvas.viewport(size.width as usize, size.height as usize)
        else {
            return Ok(());
        };
        let point = [
            left as i32 + (x + canvas.ime_origin_x()) * width as i32 / canvas.width as i32,
            top as i32 + (y + h) * height as i32 / canvas.height as i32,
        ];
        if self.focus == Some(focus) && point == self.point {
            return Ok(());
        }
        if self.focus != Some(focus) {
            self.session = NEXT.fetch_add(1, Ordering::Relaxed);
        }
        self.focus = Some(focus);
        self.point = point;
        self.show()
    }

    /// 同一控件再次被触摸时可重新唤起已手动收起的键盘，不重置候选。
    pub(crate) fn reopen(&self) {
        if self.focus.is_some() {
            let _ = self.show();
        }
    }

    /// 通知活动在 UI 线程创建、移动或移除编辑连接。
    fn show(&self) -> Result<()> {
        with_activity(|env, activity| {
            env.call_method(
                activity,
                "setEditor",
                "(JIIZI)V",
                &[
                    JValue::Long(self.session),
                    JValue::Int(self.point[0]),
                    JValue::Int(self.point[1]),
                    JValue::Bool(u8::from(self.focus.is_some_and(|f| f.password))),
                    JValue::Int(self.focus.map_or(0, |f| f.max_units)),
                ],
            )?;
            Ok(())
        })
    }

    /// 焦点丢失和挂起时先作废序号，再通知系统关闭输入法。
    pub(crate) fn close(&mut self) {
        if self.focus.take().is_some() {
            self.session = 0;
            let _ = self.show();
        }
    }
}

impl App {
    /// 在场景更新前按顺序消费输入；回车和退格沿用物理键盘的业务处理。
    pub(crate) fn receive_ime(&mut self) -> Result<()> {
        let events = std::mem::take(&mut *EVENTS.lock().unwrap_or_else(|e| e.into_inner()));
        for (session, input) in events {
            if session != self.android_ime.session
                || self.android_ime.focus.is_none()
                || editor(&self.scene) != self.android_ime.focus
            {
                continue;
            }
            match input {
                Input::Compose(text) => {
                    let end = text.len();
                    self.scene
                        .ime_preedit(text, Some((end, end)), &mut self.font);
                }
                Input::Commit(text) => {
                    self.scene.ime_preedit(String::new(), None, &mut self.font);
                    self.scene.text_input(&text, &mut self.font)?;
                }
                Input::Key(name) => {
                    if let Some(c) = &mut self.controller
                        && c.key(&name, &mut self.scene, &mut self.font, &mut self.assets)?
                    {
                        continue;
                    }
                    self.scene.key(&name, false, false)?;
                }
            }
        }
        Ok(())
    }
}
