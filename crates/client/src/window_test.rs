/// 仅基准回放固定场景时间，以免墙钟改变已生成的快照。
fn render_benchmark_active() -> bool {
    std::env::var_os("DNF_RENDER_BENCHMARK").is_some()
}

/// Windows 的回放由测试线程创建事件循环。
fn test_event_loop() -> Result<EventLoop<()>> {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    Ok(EventLoop::builder().with_any_thread(true).build()?)
}
