//! 移动端主界面与对话框共享系统字面，字号和字形缓存分别管理。
use super::{FontFaceSource, FontSource};
#[cfg(not(target_env = "ohos"))]
use super::system_dialog;
use anyhow::Result;
#[cfg(target_os = "android")]
use anyhow::ensure;
use std::sync::OnceLock;

impl FontSource {
    /// 每个进程只查询一次系统字库，禁止把桌面字库的 ASCII 优先区间带入移动端。
    pub(crate) fn mobile(size: f32) -> Result<Self> {
        static FACES: OnceLock<Vec<FontFaceSource>> = OnceLock::new();
        let mut faces = FACES
            .get_or_init(|| {
                #[cfg(target_os = "android")]
                if let Ok(faces) = android_faces() {
                    return faces;
                }
                #[cfg(not(target_env = "ohos"))]
                { system_dialog::system_faces().0 }
                // 鸿蒙由随包字面提供中文和拉丁字符，不依赖桌面 Fontconfig。
                #[cfg(target_env = "ohos")]
                { Vec::new() }
            })
            .clone();
        #[cfg(target_os = "android")]
        ensure!(!faces.is_empty(), "未找到系统界面字体");
        for face in &mut faces {
            face.pixel_size = size;
        }
        Ok(Self {
            faces,
            monochrome: false,
        })
    }
}

/// API 29 起用系统匹配器读取设备实际使用的无衬线字体和简体中文字面。API 28 由 fontique 查询。
#[cfg(target_os = "android")]
fn android_faces() -> Result<Vec<FontFaceSource>> {
    use std::{
        ffi::{CStr, c_char, c_void},
        sync::Arc,
    };
    type Handle = *mut c_void;
    let mut matched = vec![];
    // SAFETY: 按 NDK font_matcher.h、font.h 解析全部符号后才创建对象。
    // 文件名在关闭 AFont 前复制，所有句柄均在卸载动态库前归还。
    unsafe {
        let lib = libloading::Library::new("libandroid.so")?;
        let create = lib.get::<unsafe extern "C" fn() -> Handle>(b"AFontMatcher_create")?;
        let destroy = lib.get::<unsafe extern "C" fn(Handle)>(b"AFontMatcher_destroy")?;
        let locales =
            lib.get::<unsafe extern "C" fn(Handle, *const c_char)>(b"AFontMatcher_setLocales")?;
        let find = lib.get::<unsafe extern "C" fn(
            Handle,
            *const c_char,
            *const u16,
            u32,
            *mut u32,
        ) -> Handle>(b"AFontMatcher_match")?;
        let file =
            lib.get::<unsafe extern "C" fn(Handle) -> *const c_char>(b"AFont_getFontFilePath")?;
        let index =
            lib.get::<unsafe extern "C" fn(Handle) -> usize>(b"AFont_getCollectionIndex")?;
        let close = lib.get::<unsafe extern "C" fn(Handle)>(b"AFont_close")?;
        let matcher = create();
        ensure!(!matcher.is_null(), "系统字体匹配器不可用");
        locales(matcher, c"zh-CN".as_ptr());
        for ch in ['A', '简', '한', '★'] {
            let text = ch as u16;
            let font = find(
                matcher,
                c"sans-serif".as_ptr(),
                &text,
                1,
                std::ptr::null_mut(),
            );
            if !font.is_null() {
                let name = file(font);
                if !name.is_null() {
                    let key = (
                        CStr::from_ptr(name).to_string_lossy().into_owned(),
                        index(font),
                    );
                    if !matched.contains(&key) {
                        matched.push(key);
                    }
                }
                close(font);
            }
        }
        destroy(matcher);
    }
    let mut faces = vec![];
    let mut files = std::collections::BTreeMap::new();
    for (path, index) in matched {
        if !files.contains_key(&path) {
            let Ok(bytes) = dnf_pvf::FileBytes::open(&path) else {
                continue;
            };
            files.insert(path.clone(), Arc::new(bytes));
        }
        let raw = files[&path].clone();
        if swash::FontRef::from_index(&raw, index).is_none() {
            continue;
        }
        eprintln!("Android system font {path} #{index}");
        faces.push(FontFaceSource {
            raw,
            index,
            pixel_size: 0.,
            preferred_ranges: vec![],
        });
    }
    ensure!(
        "A简体中文".chars().all(|c| faces
            .iter()
            .any(|f| swash::FontRef::from_index(&f.raw, f.index)
                .is_some_and(|r| r.charmap().map(c) != 0))),
        "系统匹配器未返回完整字面"
    );
    Ok(faces)
}
