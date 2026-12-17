//! 仅供 Python 启动的 Rust 测试进程，普通客户端不编译刺激入口。
use super::*;
use dnf_game::character::active_status::{ActiveStatus, ActiveStatusSource};

/// Python 每个进程独立传入临时频道、临时账号和事件文件。无外部输入时不启动网络。
#[test]
fn replay() -> Result<()> {
    let Ok(args) = std::env::var("DNF_STATUS_TEST_ARGS") else {
        return Ok(());
    };
    let args: Vec<String> = serde_json::from_str(&args)?;
    ensure!(
        args.windows(2)
            .any(|w| w[0] == "--server" && w[1].starts_with("127.0.0.1:")),
        "test requires loopback"
    );
    run_cli(&args)
}

/// 按测试给定的入口参数请求自己的状态，所有收发和回执都交给正式对象。
pub(super) fn apply(flow: &mut CharacterFlow, command: &serde_json::Value) -> Result<()> {
    ensure!(
        flow.dungeon.as_ref().is_some_and(|d| d.ready()),
        "room not ready"
    );
    let actor = if command["apc"] == true {
        &mut flow.dungeon.as_mut().context("test room")?.fixture_controlled_apc()?.runtime
    } else {
        &mut flow.active.as_mut().context("test actor")?.player.runtime
    };
    let kind = ActiveStatus::from_id(command["id"].as_i64().context("status id")?.try_into()?)?;
    if command["remove"] == true {
        actor.remove_active_status(kind, true)?;
        return Ok(());
    }
    let mut slot = kind.parameters(
        &actor.resources.statuses.table,
        command["level"].as_i64().unwrap_or(5).try_into()?,
        actor.queue.object_flags,
    );
    if matches!(kind, ActiveStatus::WeaponBreak | ActiveStatus::ArmorBreak) {
        // 固定第一抽为零，仍执行原千分率比较、装备门、频道命令和持久化。
        let seed = (0..)
            .find(|&seed| {
                dnf_game::random::SeededRandom { seed }
                    .next_value()
                    .is_multiple_of(1000)
            })
            .unwrap();
        actor.damage.random.borrow_mut().seed = seed;
        actor.damage.clock = || 0;
        slot.parameters[0] = 1;
    }
    let source = ActiveStatusSource::character(actor)?;
    let changed = actor.request_active_status(&slot, source)?;
    if command["apc"] == true {
        ensure!(changed,"APC status rejected at level {}",slot.level);
    }
    Ok(())
}
