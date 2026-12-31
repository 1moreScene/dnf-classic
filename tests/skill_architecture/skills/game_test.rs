//! 复用房间夹具，固定怪物受击时钟及其独立种子。与客户端共享输入及行为断言。
use crate as dnf_game;
include!("support/replay_test.rs");
#[path = "at_gunner/at_spitfire/c4/remote_test.rs"]
mod at_c4;
#[path = "at_gunner/common/fast_knee/action_test.rs"]
mod at_fast_knee;
#[path = "support/battle_test.rs"]
mod battle;
#[path = "gunner/spitfire/c4/remote_test.rs"]
mod c4;
#[path = "gunner/mechanic/gaebolg/delivery_test.rs"]
mod delivery;
#[path = "gunner/common/fast_knee/action_test.rs"]
mod fast_knee;
#[path = "gunner/mechanic/gaebolg/punch_test.rs"]
mod gaebolg;
#[path = "swordman/common/hard_attack/action_test.rs"]
mod hard_attack;
#[path = "support/melee_test.rs"]
mod melee;
#[path = "fighter/common/single_kick/action_test.rs"]
mod single_kick;
#[path = "swordman/common/upper_slash/action_test.rs"]
mod upper_slash;

struct ContextData;
impl ContextData {
    /// 角色和战斗均逐次新建，只有 PVF 与地图目录只读共享。
    fn new() -> Result<Self> {
        Ok(Self)
    }
    /// 拆分时钟可控的地下城受击和动作输入两类用例。
    fn capture(&mut self, c: &Case) -> Result<Option<Vec<Value>>> {
        let (a, maps) = super::antberr_archive();
        match c.stage {
            Stage::Room => Ok(Some(battle::room(a, maps, c)?)),
            Stage::Action => Ok(Some(battle::action(a, c)?)),
            _ => Ok(None),
        }
    }
}
/// 战斗用例要求真实怪物生命变化。
fn validate(c: &Case, trace: &[Value]) -> Result<()> {
    if c.stage == Stage::Room {
        ensure!(
            trace
                .iter()
                .any(|r| r["targets"][0][1] != trace[0]["targets"][0][1])
        );
    }
    Ok(())
}

use dnf_game::input::BindingInputContext;
use dnf_protocol::nudp::PeerMessage;
const CONTROL_SEAT: u8 = 0;
/// 在公共提交点两侧读取请求。序列中不合并相同负载的多个消息。
fn tick(
    c: &Case,
    p: &mut PlayerCharacter,
    t: i32,
    keys: &mut BindingInputContext,
    map: Option<&dnf_game::world::CNRDMap>,
    out: &mut Vec<PeerMessage>,
) -> Result<Value> {
    c.interrupt(p, t)?;
    for (key, down) in c.input(t) {
        keys.primary
            .set_key(keyboard_index(key).context("未知按键")?, down);
    }
    let held = p
        .skill_environment
        .bindings
        .sample(keys, &mut p.runtime, true);
    p.update(t, &held, map)?;
    let pending = p
        .runtime
        .queue
        .pending
        .as_ref()
        .map(|v| json!([v.state.native_code(), v.arguments, v.priority, v.sent]));
    p.apply_notifications(Some(out))?;
    Ok(json!({"keys":c.input(t),"pending":pending,"after":format!("{:?}",p.runtime.queue.pending)}))
}

#[path = "gunner/spitfire/c4/delivery_test.rs"]
mod c4_delivery;

#[path = "support/melee_delivery_test.rs"]
mod melee_delivery;

#[path = "phase6/jobs_test.rs"]
mod phase6;

#[path = "phase6/lift_upper_test.rs"]
mod lift_upper_test;

#[path = "phase6/aerial_knee_test.rs"]
mod aerial_knee_test;

#[path = "phase6/upper_test.rs"]
mod upper_test;

#[path = "phase6/fighter_melee_test.rs"]
mod fighter_melee_test;

#[path = "phase6/gunner_test.rs"]
mod gunner_test;
