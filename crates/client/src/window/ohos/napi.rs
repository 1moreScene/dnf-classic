//! 对应 SDK 的 node_api.h、js_native_api.h。所有 napi_value 在本次回调中消费。
use super::{Event, TouchPhase, log, send};
use anyhow::{Result, bail, ensure};
use std::{
    ffi::{CStr, c_char, c_void},
    ptr::{null, null_mut},
};

type Ptr = *mut c_void;
type Function = unsafe extern "C" fn(Ptr, Ptr) -> Ptr;
type CallJs = unsafe extern "C" fn(Ptr, Ptr, Ptr, Ptr);
#[repr(C)]
struct Module {
    version: i32,
    flags: u32,
    filename: *const c_char,
    init: Function,
    name: *const c_char,
    private: Ptr,
    reserved: [Ptr; 4],
}

#[link(name = "ace_napi.z")]
unsafe extern "C" {
    fn napi_module_register(module: *mut Module);
    fn napi_create_function(
        env: Ptr,
        name: *const c_char,
        len: usize,
        cb: Function,
        data: Ptr,
        result: *mut Ptr,
    ) -> i32;
    fn napi_set_named_property(env: Ptr, object: Ptr, name: *const c_char, value: Ptr) -> i32;
    fn napi_get_cb_info(
        env: Ptr,
        info: Ptr,
        count: *mut usize,
        argv: *mut Ptr,
        this: *mut Ptr,
        data: *mut Ptr,
    ) -> i32;
    fn napi_get_value_string_utf8(
        env: Ptr,
        value: Ptr,
        buffer: *mut c_char,
        capacity: usize,
        length: *mut usize,
    ) -> i32;
    fn napi_get_value_double(env: Ptr, value: Ptr, result: *mut f64) -> i32;
    fn napi_get_value_bool(env: Ptr, value: Ptr, result: *mut bool) -> i32;
    fn napi_get_undefined(env: Ptr, result: *mut Ptr) -> i32;
    fn napi_create_string_utf8(
        env: Ptr,
        value: *const c_char,
        length: usize,
        result: *mut Ptr,
    ) -> i32;
    fn napi_create_uint32(env: Ptr, number: u32, result: *mut Ptr) -> i32;
    fn napi_call_function(
        env: Ptr,
        this: Ptr,
        function: Ptr,
        count: usize,
        args: *const Ptr,
        result: *mut Ptr,
    ) -> i32;
    fn napi_create_threadsafe_function(
        env: Ptr,
        func: Ptr,
        resource: Ptr,
        name: Ptr,
        max: usize,
        threads: usize,
        data: Ptr,
        finalize: Option<unsafe extern "C" fn(Ptr, Ptr, Ptr)>,
        context: Ptr,
        call: CallJs,
        result: *mut Ptr,
    ) -> i32;
    fn napi_call_threadsafe_function(function: Ptr, data: Ptr, mode: i32) -> i32;
    fn napi_release_threadsafe_function(function: Ptr, mode: i32) -> i32;
    fn napi_throw_error(env: Ptr, code: *const c_char, message: *const c_char) -> i32;
}

/// 由动态加载器调用，与 NAPI_MODULE 宏的构造函数注册过程一致。
#[unsafe(no_mangle)]
pub extern "C" fn dnf_register_module() {
    static mut MODULE: Module = Module {
        version: 1,
        flags: 0,
        filename: null(),
        init,
        name: c"dnf_client".as_ptr(),
        private: null_mut(),
        reserved: [null_mut(); 4],
    };
    // SAFETY: 结构体具有静态寿命，注册后 Rust 不再访问。
    unsafe { napi_module_register(&raw mut MODULE) };
}

#[used]
#[unsafe(link_section = ".init_array")]
static REGISTER: extern "C" fn() = dnf_register_module;

const METHODS: [&CStr; 6] = [c"start", c"surface", c"touch", c"active", c"input", c"stop"];

/// 用固定方法表登记回调，函数数据只存下标，不借用局部变量。
unsafe extern "C" fn init(env: Ptr, exports: Ptr) -> Ptr {
    for (index, name) in METHODS.iter().enumerate() {
        let mut func = null_mut();
        // SAFETY: 本次初始化回调持有 env 及 exports，方法名为静态字符串。
        unsafe {
            if napi_create_function(
                env,
                name.as_ptr(),
                name.to_bytes().len(),
                dispatch,
                index as Ptr,
                &mut func,
            ) != 0
                || napi_set_named_property(env, exports, name.as_ptr(), func) != 0
            {
                return null_mut();
            }
        }
    }
    exports
}

/// 只在 ArkUI 回调中读取参数，拒绝错误类型或缺失参数。
unsafe extern "C" fn dispatch(env: Ptr, info: Ptr) -> Ptr {
    let mut argv = [null_mut(); 4];
    let mut count = argv.len();
    let mut data = null_mut();
    let mut result = null_mut();
    // SAFETY: SDK 最多写入 count 个参数；此作用域不会将任何 napi_value 传给游戏线程。
    unsafe {
        if napi_get_cb_info(
            env,
            info,
            &mut count,
            argv.as_mut_ptr(),
            null_mut(),
            &mut data,
        ) != 0
        {
            return null_mut();
        }
        if let Err(error) = parse(env, data as usize, &argv[..count.min(argv.len())]) {
            log(&format!("鸿蒙平台事件失败 {error:#}"));
            napi_throw_error(env, null(), c"DNF platform event failed".as_ptr());
            return null_mut();
        }
        napi_get_undefined(env, &mut result);
    }
    result
}

/// TouchType 在 SDK 的 enums.d.ts 中依次为 Down、Up、Move、Cancel。
fn parse(env: Ptr, method: usize, args: &[Ptr]) -> Result<()> {
    let number = |arg| -> Result<f64> {
        let mut n = 0.;
        // SAFETY: 参数均来自本次 JS 调用，SDK 自行检查值类型。
        ensure!(
            unsafe { napi_get_value_double(env, arg, &mut n) } == 0 && n.is_finite(),
            "无效数值"
        );
        Ok(n)
    };
    let string = |arg| -> Result<String> {
        let mut len = 0;
        // SAFETY: 先取得 UTF-8 字节数，再提供包含结尾空字符的完整缓冲区。
        unsafe {
            ensure!(
                napi_get_value_string_utf8(env, arg, null_mut(), 0, &mut len) == 0,
                "无效字符串"
            );
            let mut buf = vec![0; len + 1];
            ensure!(
                napi_get_value_string_utf8(env, arg, buf.as_mut_ptr().cast(), buf.len(), &mut len)
                    == 0,
                "读取字符串失败"
            );
            buf.truncate(len);
            Ok(String::from_utf8(buf)?)
        }
    };
    match (method, args) {
        (0, &[root, files, cb]) => super::start(
            string(root)?.into(),
            string(files)?.into(),
            Notify::new(env, cb)?,
        )?,
        (1, &[id, w, h]) => send(Event::Surface(
            string(id)?.parse()?,
            [number(w)? as u32, number(h)? as u32],
        )),
        (2, &[id, phase, x, y]) => {
            let phase = match number(phase)? as i32 {
                0 => TouchPhase::Started,
                1 => TouchPhase::Ended,
                2 => TouchPhase::Moved,
                3 => TouchPhase::Cancelled,
                _ => return Ok(()),
            };
            send(Event::Touch(
                number(id)? as u64,
                phase,
                [number(x)?, number(y)?],
            ));
        }
        (3, &[value]) => {
            let mut active = false;
            // SAFETY: 在本次调用内读取布尔值。
            ensure!(
                unsafe { napi_get_value_bool(env, value, &mut active) } == 0,
                "无效窗口状态"
            );
            send(Event::Active(active));
        }
        (4, &[session, text, key]) => send(Event::Input(
            number(session)? as u32,
            string(text)?,
            string(key)?,
        )),
        (5, &[]) => send(Event::Stop),
        _ => bail!("窗口事件参数不匹配"),
    }
    Ok(())
}

pub(super) struct Notify(Ptr);
// SAFETY: 唯一跨线程持有的句柄为 napi_threadsafe_function，初始线程数为一。
unsafe impl Send for Notify {}
struct Message(&'static str, u32);

impl Notify {
    /// 将 ArkTS 函数包装成只可投递消息的线程安全句柄。
    fn new(env: Ptr, callback: Ptr) -> Result<Self> {
        let mut name = null_mut();
        let mut function = null_mut();
        // SAFETY: SDK 保持 JS 回调存活，游戏线程不保留 env 或普通 JS 引用。
        unsafe {
            ensure!(
                napi_create_string_utf8(env, c"DNF".as_ptr(), 3, &mut name) == 0
                    && napi_create_threadsafe_function(
                        env,
                        callback,
                        null_mut(),
                        name,
                        0,
                        1,
                        null_mut(),
                        None,
                        null_mut(),
                        invoke,
                        &mut function
                    ) == 0,
                "创建 ArkUI 通知失败"
            );
        }
        Ok(Self(function))
    }

    /// 投递失败时由当前线程回收消息，成功后只在 invoke 内释放。
    pub(super) fn send(&self, kind: &'static str, session: u32) {
        let ptr = Box::into_raw(Box::new(Message(kind, session)));
        // SAFETY: napi_tsfn_nonblocking 不阻塞游戏线程，消息所有权只转移一次。
        unsafe {
            if napi_call_threadsafe_function(self.0, ptr.cast(), 0) != 0 {
                drop(Box::from_raw(ptr));
            }
        }
    }
}

impl Drop for Notify {
    /// 允许系统排空已入队的通知后再销毁 JS 引用。
    fn drop(&mut self) {
        // SAFETY: 唯一所有者只调用一次 napi_tsfn_release。
        unsafe {
            napi_release_threadsafe_function(self.0, 0);
        }
    }
}

/// 环境销毁时 SDK 会传空 env，仍须释放每个正在排队的消息。
unsafe extern "C" fn invoke(env: Ptr, function: Ptr, _: Ptr, data: Ptr) {
    // SAFETY: 仅接收 send 成功转交的 Message。
    let message = unsafe { Box::from_raw(data.cast::<Message>()) };
    if env.is_null() || function.is_null() {
        return;
    }
    let mut this = null_mut();
    let mut args = [null_mut(); 2];
    // SAFETY: 当前由系统在 JS 线程内调用，所有值的生命周期限定在回调内。
    unsafe {
        if napi_get_undefined(env, &mut this) == 0
            && napi_create_string_utf8(
                env,
                message.0.as_ptr().cast(),
                message.0.len(),
                &mut args[0],
            ) == 0
            && napi_create_uint32(env, message.1, &mut args[1]) == 0
        {
            napi_call_function(env, this, function, args.len(), args.as_ptr(), null_mut());
        }
    }
}
