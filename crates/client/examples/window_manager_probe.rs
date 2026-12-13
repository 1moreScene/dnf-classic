//! 供 Python 回放原窗口父容器、焦点字段和池生命周期，完全不启动桌面窗口。
use anyhow::{Context, Result};
use dnf_client::game_ui::{CNRDInterfaceManager, WindowHandle, WindowKind};
use serde_json::{Value, json};

/// 读取明确操作序列并逐步报告状态，失败操作也保留此前所有者以验证原子性。
fn main() -> Result<()> {
    let input = std::env::args()
        .nth(1)
        .context("operation JSON path required")?;
    let actions: Vec<Value> = serde_json::from_slice(&std::fs::read(input)?)?;
    let mut manager = CNRDInterfaceManager::default();
    let mut handles: Vec<WindowHandle> = Vec::new();
    let mut reports = Vec::new();
    for action in actions {
        let mut opened = None;
        let mut dispatched = Vec::new();
        let result: Result<()> = match action["op"].as_str().context("operation name required")? {
            "open" => {
                let kind: WindowKind = serde_json::from_value(action["kind"].clone())?;
                manager.open(kind, [0, 0]).map(|handle| {
                    opened = Some(handles.len());
                    handles.push(handle);
                })
            }
            "focus" | "raise" | "close" | "move" => {
                let index = action["handle"].as_u64().context("handle index required")? as usize;
                let handle = *handles.get(index).context("unknown handle index")?;
                match action["op"].as_str().unwrap() {
                    "focus" => manager.focus(handle),
                    "raise" => manager.raise(handle),
                    "close" => manager.close(handle),
                    _ => manager
                        .move_window(handle, serde_json::from_value(action["position"].clone())?),
                }
            }
            "close_all" => manager.close_all(),
            "close_popup_type" => {
                manager.close_popup_type(serde_json::from_value(action["id"].clone())?)
            }
            "proc" => {
                manager.proc();
                Ok(())
            }
            "escape" => {
                manager.dispatch_escape(|window| {
                    dispatched.push(window.kind);
                    serde_json::to_value(window.kind).ok().as_ref() == Some(&action["handled"])
                });
                Ok(())
            }
            "keepFocus" => {
                manager.keepFocus();
                Ok(())
            }
            "releaseFocus" => {
                manager.releaseFocus();
                Ok(())
            }
            "setWaiting" => {
                manager.setWaiting();
                Ok(())
            }
            "releaseWaiting" => {
                manager.releaseWaiting();
                Ok(())
            }
            _ => anyhow::bail!("unknown operation"),
        };
        reports.push(json!({"opened":opened,"error":result.err().map(|error|error.to_string()),"dispatched":dispatched,
            "visible":manager.visible().map(|window|json!({"handle":window.handle,"kind":window.kind,"layer":window.kind.layer(),"position":window.position,"focused":manager.focused(window.handle)})).collect::<Vec<_>>(),
            "gameplay_input":manager.accepts_gameplay_input(),"manager":manager}));
    }
    serde_json::to_writer(std::io::stdout(), &reports)?;
    Ok(())
}
