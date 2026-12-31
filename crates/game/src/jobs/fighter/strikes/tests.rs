//! 原入口、命中和 15h/回收经正式角色、技能表和场景对象回放。
use super::*;
use crate::{
    character::StateRequest,
    collision::CollisionBox,
    combat::{character_hit::HitCharacter, hit_receive::HitCallback},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, StationaryObjectPacket},
};
use serde_json::Value;
mod weapon;

const OWNER: [u16; 2] = [0x111, 7];
const SEAT: u8 = 1;

/// 直接读取项目使用的 PVF 和本地原指令生成的独立样本。
fn resources() -> Result<(Archive, Value)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(
        root.join("dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let samples = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/fighter-strikes.json"),
    )?)?;
    Ok((pvf, samples))
}

/// 控制者和副本使用相同的学习与装备状态，角色身份由场景安装。
fn fighter(pvf: &Archive, level: u8, remote: bool) -> Result<PlayerCharacter> {
    let mut a = PlayerCharacter::load_job(pvf, 1, [400., 230., 0.], 0, 0, 60, 0)?;
    a.install_skills(pvf, &[[6, level], [17, level], [84, level], [86, level]])?;
    a.runtime.network_identity = Some(OWNER);
    a.runtime.controlling = !remote;
    a.runtime.physics.locally_controlled = !remote;
    a.runtime.resources.facing = Direction::Right;
    a.objects.install_scene(OWNER, remote, [].into());
    Ok(a)
}

/// 从实际 05 接收入口走状态离开、进入与指令表重建。
fn enter(a: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    a.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: false,
    })?;
    Ok(())
}

/// 直接检查 +3B0、+1A4、+4BC 安装结果及缓存中实际改写的攻击值。
fn check_attack(a: &PlayerCharacter, row: &Value) {
    let r = &a.runtime;
    let atk = &r.resources.motions.attack;
    assert_eq!(
        r.resources.motions.getCurrentAnimation().unwrap().0.index as i64,
        row["motion"].as_i64().unwrap()
    );
    assert_eq!(
        atk.damage_bonus + 100,
        row["percent"].as_i64().unwrap() as i32
    );
    assert_eq!(atk.damage, row["fixed"].as_f64().unwrap() as f32);
    for axis in 0..2 {
        assert_eq!(
            r.movement.rate_sources[axis] as i64,
            row["rate"][axis].as_i64().unwrap()
        );
        assert_eq!(
            r.movement.rate_multipliers[axis].to_bits(),
            row["rate"][4 + axis].as_u64().unwrap() as u32
        );
    }
}

/// 用绑定表采样真实设备键，让公共输入、技能消耗、05 回送一起运行。
fn press(a: &mut PlayerCharacter, id: i32, now: i32) -> Result<()> {
    let entries = &mut a.runtime.skill_input.entries;
    let slot = entries
        .iter()
        .position(|entry| *entry == Some(id))
        .context("技能未登记指令表")?;
    entries.swap(slot, 0);
    let mut keys = crate::input::BindingInputContext::default();
    keys.primary
        .set_key(a.skill_environment.bindings.shortcuts[0], true);
    let held = a
        .skill_environment
        .bindings
        .sample(&mut keys, &mut a.runtime, true);
    a.update(now, &held, None)?;
    a.apply_local_notifications()
}

/// 普通按键进入 05，覆盖站立、普通跳跃与冲刺攻击中段，确认只对当次技能扣费并正确延迟冷却。
#[test]
fn fighter_strikes_shortcuts() -> Result<()> {
    let (pvf, _) = resources()?;
    for (id, state) in [
        (LOW, State::DamageLowKick),
        (STOMP, State::Stomp),
        (DASH, State::DashAfterDash),
        (EARTH, State::EarthBreak),
    ] {
        let mut a = fighter(&pvf, 1, false)?;
        a.update(0, &Default::default(), None)?;
        match id {
            STOMP => {
                enter(&mut a, CharacterState::Jump, &[0, 0, 0])?;
                enter(&mut a, CharacterState::Jump, &[1, 0, 470])?;
            }
            DASH => {
                enter(&mut a, CharacterState::DashAttack, &[])?;
                a.runtime.resources.motions.seek_frame(2, 0)?;
                a.runtime.resources.motions.advance(0)?;
            }
            _ => {}
        }
        let mp = a.usage.mp.value;
        press(&mut a, id, 10)?;
        assert_eq!(
            a.runtime.action.state.job::<State>(),
            Some(state),
            "技能 {id}"
        );
        assert!(a.usage.mp.value < mp, "技能 {id}");
        assert_eq!(
            a.runtime.skills.skills[&id].isInCoolTime(10),
            matches!(id, LOW | EARTH),
            "技能 {id}"
        );
    }
    Ok(())
}

/// 6DCCBE 经 +798 打开强制上勾拳、强制前踢。未学对应被动时同一快捷键不能中止状态 55。
#[test]
fn fighter_dash_cancel_shortcuts() -> Result<()> {
    let (pvf, _) = resources()?;
    for (id, passive, next) in [(5, 23, State::LiftUpper), (46, 47, State::SingleKick)] {
        for learned in [false, true] {
            let mut a = fighter(&pvf, 1, false)?;
            a.install_skills(&pvf, &[[84, 1], [id, 1], [passive, u8::from(learned)]])?;
            a.update(0, &Default::default(), None)?;
            enter(&mut a, CharacterState::DashAttack, &[])?;
            enter(&mut a, CharacterState::for_job(State::DashAfterDash), &[0])?;
            assert_eq!(
                a.runtime.skills.skills[&i32::from(id)].enabled_for_state,
                learned
            );
            let mp = a.usage.mp.value;
            press(&mut a, i32::from(id), 10)?;
            let expected = if learned { next } else { State::DashAfterDash };
            assert_eq!(
                a.runtime.action.state.job::<State>(),
                Some(expected),
                "技能 {id} 被动 {passive} 学习 {learned}"
            );
            assert_eq!(a.usage.mp.value < mp, learned);
            assert_eq!(a.runtime.skills.skills[&DASH].isInCoolTime(10), learned);
        }
    }
    Ok(())
}

/// 下段踢从站立、普攻进入时仅第二种继承前进参数。
#[test]
fn fighter_low_kick_entry() -> Result<()> {
    let (pvf, data) = resources()?;
    for level in [1, 5, 20] {
        let mut a = fighter(&pvf, level, false)?;
        for stage in 0..2 {
            if stage == 1 {
                enter(&mut a, CharacterState::NormalAttack, &[0])?;
            }
            enter(
                &mut a,
                CharacterState::for_job(State::DamageLowKick),
                &[LOW],
            )?;
            let row = &data["6"][level.to_string()][stage];
            check_attack(&a, row);
            let x = a.runtime.movement.axes[0].parameters;
            assert_eq!(
                x.straight_speed,
                row["movement"][1].as_u64().unwrap() as i32
            );
            assert_eq!(x.acceleration, row["movement"][4].as_u64().unwrap() as i32);
            enter(&mut a, CharacterState::Standing, &[])?;
        }
    }
    Ok(())
}

/// 鹰踏只在普通跳跃中开启。反跳不重置总次数，末击每个触点保留 Hit 但只发一份 LastHit。
#[test]
fn fighter_stomp_contacts_and_cooldown() -> Result<()> {
    let (pvf, data) = resources()?;
    let bounds = CollisionBox::from_bounds([400, 222, 32, 31, 12, 8]);
    for level in [1, 5, 20] {
        let mut a = fighter(&pvf, level, false)?;
        enter(&mut a, CharacterState::Jump, &[0, 0, 0])?;
        assert!(!a.runtime.skills.skills[&STOMP].enabled_for_state);
        enter(&mut a, CharacterState::Jump, &[1, 0, 470])?;
        let total = a.runtime.skills.skills[&STOMP].level_data(1, i32::from(level), None);
        assert!(total > 1);
        for i in 0..total {
            let last = i + 1 == total;
            assert!(a.runtime.skills.skills[&STOMP].enabled_for_state);
            enter(&mut a, CharacterState::for_job(State::Stomp), &[])?;
            check_attack(&a, &data["17"][level.to_string()][usize::from(last)]);
            let layer = if last { "lastkick.ani" } else { "/kick.ani" };
            assert!(
                a.effects
                    .animations
                    .iter()
                    .any(|e| e.attached && e.path.ends_with(layer))
            );
            let before = a.objects.effects.len();
            for _ in 0..2 {
                a.attack_contact_point(bounds, 211)?;
            }
            let hits = &a.objects.effects[before..];
            assert_eq!(hits.len(), 2 + usize::from(last));
            assert!(hits.iter().all(|e| e.independent
                && e.position == [415, 211, 36]
                && e.animation.rotation.abs() <= 0.8));
            assert_eq!(
                hits.iter()
                    .filter(|e| e.path.ends_with("lasthit.ani"))
                    .count(),
                usize::from(last)
            );
            let jump = a.runtime.pending_request().context("鹰踏未申请反跳")?;
            assert_eq!(jump.state, CharacterState::Jump);
            assert_eq!(
                jump.arguments,
                [1, 0, a.runtime.resources.attributes.jump_power * 8 / 10]
            );
            a.apply_local_notifications()?;
            assert_eq!(a.runtime.action.state, CharacterState::Jump);
            assert!(!a.runtime.skills.skills[&STOMP].isInCoolTime(0));
        }
        assert!(!a.runtime.skills.skills[&STOMP].enabled_for_state);
        enter(&mut a, CharacterState::Standing, &[])?;
        assert!(a.runtime.skills.skills[&STOMP].isInCoolTime(0));
        a.update(1800, &Default::default(), None)?;
        assert!(a.objects.effects.is_empty());
    }
    let mut peer = fighter(&pvf, 1, true)?;
    enter(&mut peer, CharacterState::Jump, &[0, 0, 0])?;
    enter(&mut peer, CharacterState::Jump, &[1, 0, 470])?;
    enter(&mut peer, CharacterState::for_job(State::Stomp), &[])?;
    // 94464D 的六个回调都能看到 STUCK，触点不受仅成功后才确认的抓取门影响。
    let mut target = fighter(&pvf, 1, false)?;
    let packet = dnf_protocol::peer::HitPacket {
        attacker: OWNER,
        target: [0x111, 22],
        contact_x_bits: 400f32.to_bits(),
        contact_remaining: [222, 32, 31, 12, 8],
        stuck: true,
        random_seed: 123,
    };
    target.runtime.network_identity = Some(packet.target);
    let hp = target.runtime.hp.value;
    let result = crate::combat::character_hit::receive_initial_character_hit(
        &packet,
        &mut peer,
        &mut target,
        &crate::combat::damage::DamageRules::load(&pvf)?,
    )?;
    assert!(result.received && result.callbacks.len() == 6);
    assert_eq!(target.runtime.hp.value, hp);
    assert_eq!(peer.objects.effects.len(), 1);
    assert_eq!(peer.objects.effects[0].position, [415, 230, 36]);
    assert!(peer.runtime.pending_request().is_none());
    Ok(())
}

/// 从前冲攻击开始反复按普通攻击键，指令表须按实际段号和疾风连击等级逐段重开。
#[test]
fn fighter_dash_command() -> Result<()> {
    use crate::character::input::LogicalKey;
    let (pvf, _) = resources()?;
    for extra in [false, true] {
        let mut p = fighter(&pvf, 1, false)?;
        if extra {
            p.install_skills(&pvf, &[[84, 1], [85, 1]])?;
        }
        enter(&mut p, CharacterState::DashAttack, &[])?;
        let key = p.skill_environment.bindings.keys[&(LogicalKey::Attack as i32)].key;
        let mut keys = crate::input::BindingInputContext::default();
        let mut stages = vec![];
        for t in (10..5000).step_by(10) {
            keys.primary.set_key(key, t % 40 == 10);
            let held = p.skill_environment.bindings.sample(&mut keys, &mut p.runtime, true);
            p.update(t, &held, None)?;
            if let Some(q) = p.runtime.pending_request()
                && q.state.job::<State>() == Some(State::DashAfterDash)
            {
                stages.push(q.arguments[0]);
            }
            p.apply_local_notifications()?;
            if p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert_eq!(stages, if extra { vec![0, 1, 2, 3] } else { vec![0, 1] });
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 疾风追击二段后需要被动技能。首击无 LS，后续段跳过 STUCK 并独立播放一次。
#[test]
fn fighter_dash_chain() -> Result<()> {
    let (pvf, data) = resources()?;
    for level in [1, 5, 20] {
        let mut a = fighter(&pvf, level, false)?;
        let extended = level == 20;
        if extended {
            a.install_skills(&pvf, &[[84, level], [85, 1]])?;
        }
        enter(&mut a, CharacterState::DashAttack, &[])?;
        assert_eq!(a.runtime.resources.motions.attack.damage_reaction, 1);
        assert!(!a.runtime.skills.skills[&DASH].enabled_for_state);
        let state = CharacterState::for_job(State::DashAfterDash);
        for i in 0..if extended { 4 } else { 2 } {
            a.runtime.resources.input_directions = [Direction::Right, Direction::Stopped];
            enter(&mut a, state, &[i])?;
            let row = &data["84"][level.to_string()][i as usize];
            check_attack(&a, row);
            assert_eq!(
                a.runtime.movement.axes[0].parameters.straight_speed,
                row["movement"][1].as_u64().unwrap() as i32
            );
            let n = a.objects.effects.len();
            a.hit_notification(HitCallback::Attacker, true)?;
            assert_eq!(a.objects.effects.len(), n);
            for _ in 0..2 {
                a.hit_notification(HitCallback::Attacker, false)?;
            }
            assert_eq!(a.objects.effects.len(), n + usize::from(i != 0));
            assert!(!a.runtime.skills.skills[&DASH].isInCoolTime(0));
        }
        if !extended {
            assert!(enter(&mut a, state, &[2]).is_err());
        }
        enter(&mut a, CharacterState::Standing, &[])?;
        assert!(a.runtime.skills.skills[&DASH].isInCoolTime(0));
        assert!(
            !a.effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.contains("dashafterdash"))
        );
        a.update(1800, &Default::default(), None)?;
        assert!(a.objects.effects.is_empty());
    }
    Ok(())
}

/// 定点创建、物件动作消息和销毁均经过正式场景发包入口。
fn messages(a: &mut PlayerCharacter) -> Result<Vec<PeerMessage>> {
    let mut out = Vec::new();
    a.objects.publish_creations(SEAT, &mut out)?;
    out.extend(a.objects.take_messages());
    a.objects.publish_removals(&mut out)?;
    Ok(out)
}

/// 一次推进跨过落地和收招。按 dungeon.rs 的 05 回送、collect_objects 次序发包，再按线序交给对端。
#[test]
fn fighter_earth_break_skipped_frames() -> Result<()> {
    use dnf_protocol::peer::{SET_STATE, SetStatePacket};
    let (pvf, _) = resources()?;
    let mut source = fighter(&pvf, 1, false)?;
    let mut peer = fighter(&pvf, 1, true)?;
    let state = CharacterState::for_job(State::EarthBreak);
    for a in [&mut source, &mut peer] {
        enter(a, state, &[4])?;
    }
    let motion = source.runtime.resources.current_motion().unwrap().1;
    let recovery = source.runtime.skills.skills[&EARTH].level_data(4, 1, None);
    let frame = motion.GetFrameStartTime(motion.clip.frames.len() as i32) + recovery + 1;
    source.update(frame, &Default::default(), None)?;
    let mut out = Vec::new();
    source.apply_before_collisions(Some(&mut out))?;
    assert_eq!(source.runtime.action.state, CharacterState::Standing);
    source.objects.publish_creations(SEAT, &mut out)?;
    assert_eq!(
        out.iter().map(|m| m.opcode).collect::<Vec<_>>(),
        [CREATE_PASSIVE_OBJECT, CREATE_PASSIVE_OBJECT, SET_STATE]
    );
    for msg in &out[..2] {
        let p = StationaryObjectPacket::<9>::decode_body(&msg.body)?;
        assert!(peer.receive_earth_break(p, SEAT)?);
    }
    let p = SetStatePacket::decode_body(&out[2].body)?;
    enter(
        &mut peer,
        CharacterState::from_native(p.state.into()),
        &p.arguments,
    )?;
    assert_eq!(peer.runtime.action.state, CharacterState::Standing);
    assert_eq!(peer.objects.instances.len(), 2);
    for actor in [&mut source, &mut peer] {
        actor.leave_room_objects(frame)?;
        actor.objects.reset_for_room();
        actor
            .objects
            .install_scene(OWNER, !actor.runtime.controlling, [].into());
        assert!(messages(actor)?.is_empty());
        assert!(actor.objects.instances.is_empty());
    }
    assert!(!peer.receive_earth_break(
        StationaryObjectPacket::<9>::decode_body(&out[0].body)?,
        SEAT
    )?);
    Ok(())
}

/// 落地之前切房不补发冲击波；已经落地时按房间生命周期回收，旧的主体、附层和发布身份全部失效。
#[test]
fn fighter_earth_break_interrupt_and_room_change() -> Result<()> {
    let (pvf, _) = resources()?;
    for landed in [false, true] {
        let mut a = fighter(&pvf, 1, false)?;
        enter(&mut a, CharacterState::for_job(State::EarthBreak), &[4])?;
        let clock = a.runtime.resources.current_motion().unwrap().1;
        let begin = clock.GetFrameStartTime(2);
        let end = clock.GetFrameStartTime(4);
        a.update(begin, &Default::default(), None)?;
        assert!(a.runtime.position()[2] > 0);
        assert!(messages(&mut a)?.is_empty());
        if landed {
            a.update(end, &Default::default(), None)?;
            assert_eq!(messages(&mut a)?.len(), 2);
            assert_eq!(a.objects.instances.len(), 2);
        }
        a.leave_room_objects(end)?;
        a.objects.reset_for_room();
        a.objects.install_scene(OWNER, false, [].into());
        a.update(end + 1000, &Default::default(), None)?;
        assert_eq!(a.runtime.action.state, CharacterState::Standing);
        assert!(a.objects.instances.is_empty());
        assert!(a.objects.effects.is_empty());
        assert!(
            !a.effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.contains("earthbreak"))
        );
        assert!(messages(&mut a)?.is_empty());
    }
    Ok(())
}

/// 金刚碎两端遇到同一 05；控制席产生两个有独立身份的对象，副本拒绝错误落点、载荷、重复创建。
#[test]
fn fighter_earth_break_peer_and_recycling() -> Result<()> {
    let (pvf, data) = resources()?;
    for (level, vertical, right) in [(1, 2, true), (5, 3, false), (20, 4, true)] {
        let mut host = fighter(&pvf, level, false)?;
        let mut peer = fighter(&pvf, level, true)?;
        let state = CharacterState::for_job(State::EarthBreak);
        for a in [&mut host, &mut peer] {
            a.runtime.resources.facing = if right {
                Direction::Right
            } else {
                Direction::Left
            };
            enter(a, state, &[vertical])?;
        }
        let mut created = 0;
        let mut removed = 0;
        let mut height = 0;
        for now in (0..=2200).step_by(10) {
            for a in [&mut host, &mut peer] {
                a.update(now, &Default::default(), None)?;
            }
            let [x, y, z] = host.runtime.position();
            height = height.max(z);
            for msg in messages(&mut host)? {
                match msg.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        let p = StationaryObjectPacket::<9>::decode_body(&msg.body)?;
                        let row = &data["86"][level.to_string()][created];
                        assert_eq!(u64::from(p.index), row["args"][0].as_u64().unwrap());
                        assert_eq!(
                            p.position.map(i32::from),
                            [x + if right { 50 } else { -50 }, y + 15, 0]
                        );
                        assert_eq!(z, 0);
                        assert_eq!(x > 400, right);
                        assert_eq!(
                            (y - 230).signum(),
                            match vertical {
                                2 => -1,
                                3 => 1,
                                _ => 0,
                            }
                        );
                        let bytes = p
                            .data
                            .iter()
                            .map(|v| format!("{v:02x}"))
                            .collect::<String>();
                        assert_eq!(bytes, row["data"].as_str().unwrap());
                        assert!(!peer.receive_earth_break(p.clone(), 0)?);
                        for i in 0..3 {
                            let mut bad = p.clone();
                            match i {
                                0 => bad.position[0] = i16::MAX,
                                1 => bad.data[8] ^= 1,
                                _ => bad.owner = None,
                            }
                            assert!(!peer.receive_earth_break(bad, SEAT)?);
                        }
                        assert!(peer.receive_earth_break(p.clone(), SEAT)?);
                        assert!(!peer.receive_earth_break(p.clone(), SEAT)?);
                        for a in [&host, &peer] {
                            let o = a
                                .objects
                                .instances
                                .iter()
                                .find(|o| o.peer_id == Some(p.identity))
                                .context("金刚碎物件未创建")?;
                            let atk = o.attack.as_ref().context("金刚碎未安装攻击")?;
                            assert_eq!(atk.weapon_damage_apply, p.index == 21031);
                            assert_eq!(atk.hit_wav, "BL_SHELL_HIT");
                            assert_eq!(atk.hit_integer, 50);
                            assert_eq!(atk.hit_scale, 1.);
                            let amount = f32::from_le_bytes(p.data[1..5].try_into()?);
                            assert_eq!(
                                atk.lift_up,
                                i32::from(u16::from_le_bytes(p.data[7..9].try_into()?))
                            );
                            assert_eq!(
                                o.body_scale(),
                                f32::from(u16::from_le_bytes(p.data[5..7].try_into()?)) * 0.01
                            );
                            if p.index == 21031 {
                                assert_eq!(atk.damage_bonus, amount as i32);
                                assert_eq!(o.attached.len(), 2);
                                for layer in [1, 2] {
                                    assert_eq!(o.layer_scale(layer), o.body_scale());
                                }
                            } else {
                                assert_eq!(atk.damage, amount);
                                assert_eq!(o.animation.as_ref().unwrap().flip_type, Some(3));
                            }
                            assert!(o.particle.is_none());
                        }
                        created += 1;
                    }
                    DESTROY_OBJECT => {
                        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                        peer.objects.receive_destroy(id)?;
                        removed += 1;
                    }
                    _ => anyhow::bail!("金刚碎产生额外消息 {}", msg.opcode),
                }
            }
            assert!(messages(&mut peer)?.is_empty());
            if let Some(req) = host.runtime.pending_request().cloned() {
                peer.receive_state(&req)?;
            }
            host.apply_local_notifications()?;
        }
        assert!(height > 0);
        assert_eq!((created, removed), (2, 2));
        for a in [&host, &peer] {
            assert!(a.objects.instances.is_empty());
            assert_eq!(a.runtime.action.state, CharacterState::Standing);
            assert!(
                !a.effects
                    .animations
                    .iter()
                    .any(|e| e.attached && e.path.contains("earthbreak"))
            );
        }
    }
    Ok(())
}
