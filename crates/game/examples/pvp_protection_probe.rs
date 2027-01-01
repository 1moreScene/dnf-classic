//! Python 逐步驱动实际玩家、状态、物理和伤害回报，输出当前受击者的记录。
use anyhow::Result;
use dnf_game::{
    character::{
        StateRequest,
        active_status::{ActiveStatus, ActiveStatusSource},
        grab::Grab,
        state::CharacterState,
    },
    collision::CollisionBox,
    combat::{
        character_hit::{HitCharacter, receive_attack_hit},
        damage::DamageRules,
    },
    jobs::player::PlayerCharacter,
    world::CNRDMap,
};
use dnf_protocol::peer::{HitPacket, HpDamagePacket, SET_STATE, SetStatePacket};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Case {
    maximum: i32,
    remote: bool,
    pvp: bool,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Step {
    State(i32, Vec<i32>),
    Report(i32),
    Hit(bool),
    FireHit,
    Status(i32, i32),
    Learn(u8),
    Frame(i32),
    BeforeCollision,
    AfterCollision,
    Confirm,
    Contact(u8, u8, i32, Vec<i32>),
    Deliver,
    Sync,
    Hold,
    Release(i32, i32),
    Requests(bool),
    Pause(i32),
    Height(i32, i32),
    Maximum(i32),
    Hp(i32),
    Revive,
}

/// 让物理扰动可复现，原受击随机插值仍由角色本身执行。
fn clock() -> u32 {
    0
}

/// 从成功的本体接触回调生成 05h，接收侧保持试探阶段，供 Python 控制确认到达顺序。
fn contact(
    pvf: &dnf_pvf::Archive,
    target: &mut PlayerCharacter,
    job: u8,
    skill: u8,
    state: i32,
    arguments: Vec<i32>,
) -> Result<(PlayerCharacter, SetStatePacket)> {
    let request = StateRequest {
        state: CharacterState::from_native(state),
        arguments,
        sent: true,
        priority: 0,
    };
    // 两端使用同一份 PVF 技能和试探参数，仅本地控制端可以请求确认。
    let make = |controlling| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(pvf, job, [430., 234., 0.], 0, 0, 60, 1)?;
        p.runtime.network_identity = Some([1, 1]);
        p.runtime.controlling = controlling;
        p.runtime.physics.locally_controlled = controlling;
        p.install_skills(pvf, &[[skill, 1]])?;
        p.enter_pvp(pvf)?;
        p.receive_state(&request)?;
        Ok(p)
    };
    let mut source = make(true)?;
    source.contact(target, CollisionBox::from_bounds([474, 234, 0, 10, 10, 10]))?;
    let mut out = Vec::new();
    source.apply_state_notification(Some(&mut out))?;
    anyhow::ensure!(out.len() == 1 && out[0].opcode == SET_STATE);
    Ok((make(false)?, SetStatePacket::decode_body(&out[0].body)?))
}

/// 回报先走协议编解码，伤害显示值故意与实际值分开。
fn main() -> Result<()> {
    let pvf = dnf_pvf::Archive::open("dnf-client/Script.pvf", &Default::default())?;
    let cases: Vec<Case> = serde_json::from_reader(std::io::stdin())?;
    let mut owner = PlayerCharacter::load_initial(&pvf, [430., 234., 0.], 0, 0)?;
    owner.enter_pvp(&pvf)?;
    owner.runtime.network_identity = Some([1, 1]);
    let map = CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![vec![[0; 14]; 32]; 32],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    let mut output = Vec::new();
    for case in cases {
        let mut player = PlayerCharacter::load_initial(&pvf, [474., 234., 0.], 0, 0)?;
        if case.pvp {
            player.enter_pvp(&pvf)?;
        }
        let r = &mut player.runtime;
        r.damage.clock = clock;
        r.attributes.set_base("[hp max]", case.maximum)?;
        r.assign_hp(case.maximum, true);
        r.controlling = !case.remote;
        r.physics.locally_controlled = !case.remote;
        r.network_identity = Some([1, 2]);
        let mut trace = Vec::new();
        let mut held = None;
        let mut peer = None;
        for step in case.steps {
            let r = &mut player.runtime;
            let mut out = Vec::new();
            let mut confirmed = None;
            match step {
                Step::State(state, arguments) => {
                    let state = CharacterState::from_native(state);
                    player.receive_state(&StateRequest {
                        state,
                        arguments,
                        priority: 0,
                        sent: true,
                    })?;
                    player.runtime.queue.acknowledge(state);
                }
                Step::Report(applied) => {
                    let msg = HpDamagePacket {
                        attacker: [1, 1],
                        target: [1, 2],
                        contact_x_bits: 0,
                        contact_remaining: [0; 5],
                        damage: applied.saturating_add(123),
                        applied,
                        hp: r.hp.value.saturating_sub(applied),
                        critical: false,
                        additional: 99,
                        response: 0,
                    }
                    .message();
                    let packet = HpDamagePacket::decode_body(&msg.body)?;
                    r.assign_hp(packet.hp, true);
                    r.record_damage_report(packet)?;
                }
                Step::Learn(id) => player.install_skills(&pvf, &[[id, 1]])?,
                Step::Status(index, duration) => {
                    let kind = ActiveStatus::from_id(index)?;
                    if duration == 0 {
                        anyhow::ensure!(r.remove_active_status(kind, false)?);
                    } else {
                        let slot =
                            kind.parameters(&r.resources.statuses.table, 1, r.queue.object_flags);
                        anyhow::ensure!(r.set_active_status(
                            kind,
                            1,
                            duration,
                            &slot.parameters,
                            ActiveStatusSource::character(&owner.runtime)?
                        )?);
                    }
                }
                Step::Hit(_) | Step::FireHit => {
                    let stuck = matches!(step, Step::Hit(true));
                    let mut source = PlayerCharacter::load_initial(&pvf, [430., 234., 0.], 0, 0)?;
                    source.runtime.network_identity = Some([1, 1]);
                    source.enter_pvp(&pvf)?;
                    source.receive_state(&StateRequest {
                        state: CharacterState::NormalAttack,
                        arguments: vec![0],
                        priority: 0,
                        sent: true,
                    })?;
                    if matches!(step, Step::FireHit) {
                        source
                            .runtime
                            .resources
                            .motions
                            .attack
                            .elemental_properties
                            .insert(dnf_pvf::attack::elemental_property("[fire element]"));
                    }
                    let hit = HitPacket {
                        attacker: [1, 1],
                        target: [1, 2],
                        contact_x_bits: 474_f32.to_bits(),
                        contact_remaining: [234, 0, 10, 10, 10],
                        stuck,
                        random_seed: 1,
                    };
                    let result = receive_attack_hit(
                        &hit,
                        &mut source,
                        &mut player,
                        &DamageRules::load(&pvf)?,
                        None,
                    )?;
                    anyhow::ensure!(result.received, "未进入命中回调");
                }
                Step::Frame(now) => player.update(now, &Default::default(), None)?,
                Step::BeforeCollision => {
                    player.apply_before_collisions(Some(&mut out))?;
                }
                Step::AfterCollision => player.apply_state_notification(Some(&mut out))?,
                Step::Requests(enabled) => r.queue.setEnableChangeState(enabled),
                Step::Confirm => {
                    confirmed = Some(Grab::can_confirm(&owner.runtime, &mut player, 1)?);
                }
                Step::Contact(job, skill, state, args) => {
                    peer = Some(contact(&pvf, &mut player, job, skill, state, args)?);
                }
                Step::Deliver => {
                    let (source, packet) = peer.as_mut().expect("未接触");
                    let target = source.peer_grab_request(packet.state, &packet.arguments);
                    anyhow::ensure!(target == r.network_identity);
                    anyhow::ensure!(source.bind_peer_grab([1, 2], packet.state));
                    source.receive_state(&StateRequest {
                        state: CharacterState::from_native(packet.state.into()),
                        arguments: packet.arguments.clone(),
                        priority: 0,
                        sent: true,
                    })?;
                }
                Step::Sync => {
                    let (source, _) = peer.as_mut().expect("未接触");
                    source.sync_target_with(&mut player, 0x10002, &map, Some(&mut out))?;
                }
                Step::Hold => Grab::maintain(&mut held, &mut player, 0x10002, Some(&mut out))?,
                Step::Release(push, lift) => {
                    held.take()
                        .expect("未抓取")
                        .release(&map, &owner.runtime, r, push, lift)?;
                    player.apply_state_notification(Some(&mut out))?;
                }
                Step::Height(z, constraint) => {
                    r.physics.axes[2].position = z as f32;
                    r.floating_height = constraint;
                }
                Step::Pause(duration) => r.pause_for_hit(duration)?,
                Step::Maximum(maximum) => r.attributes.set_base("[hp max]", maximum)?,
                Step::Hp(hp) => r.assign_hp(hp, true),
                Step::Revive => player.revive(1)?,
            }
            let r = &player.runtime;
            let mut sent = Vec::new();
            for msg in out {
                if msg.kind == 2 && msg.opcode == SET_STATE {
                    let packet = SetStatePacket::decode_body(&msg.body)?;
                    anyhow::ensure!([packet.network_id, packet.object_id] == [1, 2]);
                    sent.push(packet.state);
                }
            }
            trace.push(json!({
                "progress": r.pvp_protection_progress()?,
                "statuses": r.resources.statuses.active().map(|(k,_)|k as i32).collect::<Vec<_>>(),
                "sent": sent, "confirmed": confirmed, "origin": held.map(|g| g.origin),
                "state": r.action.state.native_code(), "phase":r.action.damage_phase.native_code(),
                "pending":r.pending_request().map(|q|q.state.native_code()),
                "gravity": r.action.gravity_damage_total, "down": r.action.down_damage_total,
                "marked":r.action.damage_state_marked, "start":r.action.damage_state_started_ms,
                "adjustment":r.resources.attributes.gravity.actor_adjustment,
                "acceleration": r.physics.axes[2].acceleration, "box": r.damage_box_enabled,
                "maximum":r.attributes.integer("[hp max]")?, "z":r.position()[2],
                "hp":r.hp.value, "reports":r.damage.reports.len(),
            }));
        }
        output.push(trace);
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
