//! 必须在主线程启动 AppKit 事件循环。
/// 进入独立战斗窗口，不连接正式频道。
fn main() -> anyhow::Result<()> {
    dnf_client::run_battle_benchmark()
}
