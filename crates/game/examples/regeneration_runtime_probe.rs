//! 恢复时钟与真实活动对象的无窗口验证；所有数值刺激只存在探针中。
use anyhow::Result;
use dnf_game::{
    character::{
        player_skill_environment::PlayerSkillOutput, regeneration::RegenerationClock,
        state::PauseKind,
    },
    jobs::swordman::runtime::SwordmanCharacter,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{self, Read},
};

#[derive(Deserialize)]
struct ClockOperation {
    now_ms: i32,
    pause: Option<PauseKind>,
}
#[derive(Deserialize)]
struct ClockCase {
    start_ms: i32,
    operations: Vec<ClockOperation>,
}
#[derive(Default, Deserialize)]
struct Input {
    #[serde(default)]
    clocks: Vec<ClockCase>,
    #[serde(default)]
    runtime: bool,
    #[serde(default)]
    synchronization: bool,
}
/// 读取真实 HP/技能 MP 实例及恢复余额，输出可用于核对因果顺序的状态。
fn snapshot(actor: &SwordmanCharacter) -> Value {
    json!({"now":actor.runtime.resources.now_ms,"hp":actor.runtime.hp,"mp":actor.usage.mp,
        "recovery":actor.runtime.regeneration,"hp_outputs":actor.runtime.hp_outputs,
        "pause":actor.runtime.movement.pause_kind})
}
/// 无窗口覆盖部分暂停、属性修改、满值、死亡和远端控制，不把测试结果展示在游戏 UI。
fn runtime() -> Result<Vec<Value>> {
    let archive =
        dnf_pvf::Archive::open("dnf-client/Script.pvf", &dnf_pvf::KeyMaterial::default())?;
    let mut actor = SwordmanCharacter::load_initial(&archive, [0.; 3], 0, 1000)?;
    actor.runtime.network_identity = Some([37, 501]);
    actor.runtime.assign_hp(100, true);
    actor.usage.mp.value = 100;
    actor.runtime.attributes.set_base("[hp regen speed]", 100)?;
    actor.runtime.attributes.set_base("[mp regen speed]", 20)?;
    actor.runtime.hp_outputs.clear();
    let held = BTreeSet::new();
    let mut trace = vec![snapshot(&actor)];
    actor.update(1500, &held, None)?;
    trace.push(snapshot(&actor));
    actor.runtime.pause_for_hit(700)?;
    actor.update(2000, &held, None)?;
    trace.push(snapshot(&actor));
    actor.update(3001, &held, None)?;
    trace.push(snapshot(&actor));
    actor.runtime.controlling = false;
    actor.update(4001, &held, None)?;
    trace.push(snapshot(&actor));
    actor.runtime.controlling = true;
    actor.runtime.attributes.set_base("[hp regen speed]", 200)?;
    actor.runtime.attributes.set_base("[mp regen speed]", 40)?;
    actor.update(5001, &held, None)?;
    trace.push(snapshot(&actor));
    actor.runtime.assign_hp(0, false);
    actor.update(6001, &held, None)?;
    trace.push(snapshot(&actor));
    Ok(trace)
}
/// 原待同步标记与 MP 八字节正文贯通到另一个实际对象；时间跨过 i32 符号边界。
fn synchronization() -> Result<Value> {
    let archive =
        dnf_pvf::Archive::open("dnf-client/Script.pvf", &dnf_pvf::KeyMaterial::default())?;
    let start = 2_147_483_000_i32;
    let identity = [65535, 32768];
    let mut sender = SwordmanCharacter::load_initial(&archive, [0.; 3], 0, start)?;
    let mut receiver = SwordmanCharacter::load_initial(&archive, [0.; 3], 0, start)?;
    sender.runtime.network_identity = Some(identity);
    sender.usage.mp.value = 100;
    sender.runtime.attributes.set_base("[hp regen speed]", 0)?;
    sender.runtime.attributes.set_base("[mp regen speed]", 20)?;
    receiver.runtime.network_identity = Some(identity);
    receiver.runtime.controlling = false;
    receiver.runtime.hp.dead = true;
    receiver.runtime.attributes.set_base("[mp max]", 50)?;
    receiver.skill_environment.maximum_mp = 50;
    receiver.usage.mp.value = 1;
    receiver.usage.mp.synchronization_started_ms = 777;
    let held = BTreeSet::new();
    let mut trace = Vec::new();
    for elapsed in [999, 1000, 1999, 2000, 2001, 3001, 4001, 4002, 4003] {
        sender.update(start.wrapping_add(elapsed), &held, None)?;
        let mut packets = Vec::new();
        for output in sender.skill_environment.drain_outputs() {
            if let PlayerSkillOutput::Mp(packet) = output {
                let body = packet.encode_body();
                receiver.receive_mp_body(&body)?;
                packets.push(json!({"packet":packet,"body":body}));
            }
        }
        trace.push(json!({"elapsed":sender.runtime.elapsed_ms(),"sender":sender.usage.mp,
            "receiver":receiver.usage.mp,"packets":packets,"feedback":receiver.skill_environment.outputs.len()}));
    }
    // 4BED6A 在请求内完成本体写入。帧尾发布的旧 0D 不得覆盖之后的扣费。
    let value = sender.usage.mp.getMp();
    sender.usage.mp.value = 0;
    sender
        .usage
        .mp
        .sendSetMpPacket(value, true, &mut sender.skill_environment)?;
    let immediate = sender.usage.mp.getMp();
    let pending = sender.skill_environment.outputs.iter().filter_map(|output| match output {
        PlayerSkillOutput::Mp(packet) => Some(packet.value),
        _ => None,
    }).collect::<Vec<_>>();
    sender.usage.mp.value = 0;
    sender.apply_local_notifications()?;
    let local = json!({"immediate":immediate,"pending":pending,"mp":sender.usage.mp,"outputs":sender.skill_environment.outputs.len()});
    let before = receiver.usage.mp;
    let malformed = receiver.receive_mp_body(&[0; 7]).is_err();
    let wrong = dnf_protocol::peer::MpPacket {
        identity: [65535, 32769],
        value: -2147483648,
    };
    let mismatched = receiver.receive_mp_body(&wrong.encode_body()).is_err();
    let invalid = json!({"malformed":malformed,"mismatched":mismatched,"before":before,"after":receiver.usage.mp});
    // 无场景身份时不发送伪造身份，保留待同步状态到场景注册后。
    let mut unregistered = SwordmanCharacter::load_initial(&archive, [0.; 3], 0, 0)?;
    unregistered
        .runtime
        .attributes
        .set_base("[mp regen speed]", 20)?;
    unregistered.usage.mp.value = 100;
    unregistered.update(1000, &held, None)?;
    unregistered.update(2001, &held, None)?;
    let unregistered_before =
        json!({"mp":unregistered.usage.mp,"outputs":unregistered.skill_environment.outputs.len()});
    unregistered.runtime.network_identity = Some([13, 14]);
    unregistered.update(2002, &held, None)?;
    let registered: Vec<_> = unregistered
        .skill_environment
        .drain_outputs()
        .into_iter()
        .filter_map(|output| {
            if let PlayerSkillOutput::Mp(packet) = output {
                Some(json!(packet))
            } else {
                None
            }
        })
        .collect();
    Ok(
        json!({"trace":trace,"local":local,"invalid":invalid,"unregistered":unregistered_before,"registered":registered}),
    )
}
/// 统一比较恢复专用时钟和生产活动对象；不启动窗口、传输或官方客户端。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let input: Input = serde_json::from_str(&raw)?;
    let clocks: Result<Vec<_>> = input
        .clocks
        .into_iter()
        .map(|case| {
            let mut clock = RegenerationClock::new(case.start_ms);
            let mut result = Vec::new();
            for op in case.operations {
                if let Some(pause) = op.pause {
                    clock.set_pause(pause, op.now_ms)?;
                }
                result.push(clock.advance(op.now_ms)?);
            }
            Ok(result)
        })
        .collect();
    let runtime = if input.runtime {
        runtime()?
    } else {
        Vec::new()
    };
    let synchronization = if input.synchronization {
        Some(synchronization()?)
    } else {
        None
    };
    println!(
        "{}",
        json!({"clocks":clocks?,"runtime":runtime,"synchronization":synchronization})
    );
    Ok(())
}
