//! Windows 的实时窗口线程使用性能 QoS，避免后台或混合架构调度把绘制当作节能任务。

/// 只设置当前游戏窗口线程；输入、渲染和提交仍在正常事件循环执行。
pub(super) fn configure() {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        #[repr(C)]
        struct ThreadPowerThrottlingState {
            version: u32,
            control_mask: u32,
            state_mask: u32,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            /// 取得当前线程的伪句柄，无需关闭。
            fn GetCurrentThread() -> *mut c_void;
            /// 提交当前线程的 Win32 调度信息。
            fn SetThreadInformation(
                thread: *mut c_void,
                class: i32,
                information: *const c_void,
                size: u32,
            ) -> i32;
            /// 将当前线程设为普通调度范围内的指定相对优先级。
            fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32;
            /// 查询操作系统公开的 CPU 集编号、性能等级和分配状态。
            fn GetSystemCpuSetInformation(
                information: *mut c_void,
                size: u32,
                returned: *mut u32,
                process: *mut c_void,
                flags: u32,
            ) -> i32;
            /// 为当前线程提交 CPU 集选择，编号来自本次系统查询。
            fn SetThreadSelectedCpuSets(thread: *mut c_void, ids: *const u32, count: u32) -> i32;
            /// 取得当前进程伪句柄，用于解释 CPU 集的目标进程分配位。
            fn GetCurrentProcess() -> *mut c_void;
        }
        // THREAD_POWER_THROTTLING_CURRENT_VERSION、EXECUTION_SPEED 均为 Windows API 常量 1。
        let state = ThreadPowerThrottlingState {
            version: 1,
            control_mask: 1,
            state_mask: 0,
        };
        // SAFETY: 使用当前线程伪句柄和 Win32 原结构布局；调用只影响当前线程的调度提示。
        unsafe {
            let thread = GetCurrentThread();
            // ThreadPowerThrottling = 3；关闭执行速度节流，尺寸与结构一致。
            let qos = SetThreadInformation(
                thread,
                3,
                (&state as *const ThreadPowerThrottlingState).cast(),
                std::mem::size_of_val(&state) as u32,
            ) != 0;
            // ABOVE_NORMAL = 1，仍受普通调度器管理，不使用实时优先级。
            let priority = SetThreadPriority(thread, 1) != 0;
            let mut required = 0;
            GetSystemCpuSetInformation(
                std::ptr::null_mut(),
                0,
                &mut required,
                GetCurrentProcess(),
                0,
            );
            let mut storage = vec![0u64; (required as usize).div_ceil(std::mem::size_of::<u64>())];
            let mut selected = false;
            let mut selected_count = 0;
            if required != 0
                && GetSystemCpuSetInformation(
                    storage.as_mut_ptr().cast(),
                    required,
                    &mut required,
                    GetCurrentProcess(),
                    0,
                ) != 0
            {
                let bytes =
                    std::slice::from_raw_parts(storage.as_ptr().cast::<u8>(), required as usize);
                let mut cursor = 0;
                let mut candidates = Vec::new();
                while cursor + 20 <= bytes.len() {
                    let size =
                        u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().unwrap()) as usize;
                    if size < 20 || size > bytes.len() - cursor {
                        break;
                    }
                    let kind =
                        u32::from_le_bytes(bytes[cursor + 4..cursor + 8].try_into().unwrap());
                    if kind == 0 {
                        // SYSTEM_CPU_SET_INFORMATION.CpuSet：Id +8、EfficiencyClass +18、AllFlags +19。
                        let id =
                            u32::from_le_bytes(bytes[cursor + 8..cursor + 12].try_into().unwrap());
                        let class = bytes[cursor + 18];
                        let flags = bytes[cursor + 19];
                        // Allocated 且不属于当前目标进程的 CPU 集不参与选择。
                        if flags & 2 == 0 || flags & 4 != 0 {
                            candidates.push((id, class));
                        }
                    }
                    cursor += size;
                }
                if let (Some(low), Some(high)) = (
                    candidates.iter().map(|v| v.1).min(),
                    candidates.iter().map(|v| v.1).max(),
                ) && high > low
                {
                    // 混合架构使用系统报告的最高性能等级，不写死处理器型号、核编号或数量。
                    let ids: Vec<_> = candidates
                        .iter()
                        .filter(|v| v.1 == high)
                        .map(|v| v.0)
                        .collect();
                    selected_count = ids.len();
                    selected =
                        SetThreadSelectedCpuSets(thread, ids.as_ptr(), ids.len() as u32) != 0;
                }
            }
            if std::env::var_os("DNF_FRAME_PROFILE").is_some() {
                eprintln!(
                    "Windows frame thread: performance_qos={qos}, above_normal_priority={priority}, performance_cpu_sets={selected}, selected_count={selected_count}"
                );
            }
        }
    }
}

/// 显式逐帧采样时记录当前逻辑处理器，用于核对混合架构调度，不改变游戏时钟。
pub(super) fn current_processor() -> Option<u32> {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            /// 返回调用线程当前所处处理器组内的逻辑处理器编号。
            fn GetCurrentProcessorNumber() -> u32;
        }
        // SAFETY: 此无参 Win32 查询不访问调用方内存。
        Some(unsafe { GetCurrentProcessorNumber() })
    }
    #[cfg(not(windows))]
    {
        None
    }
}
