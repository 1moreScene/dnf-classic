//! 由真实角色技能栏进入 19，借原命中通知解锁 35，经过 05 状态同步及普通空中段。
use super::*;
use crate::{
    combat::{
        character_hit::{HitCharacter, receive_initial_character_hit},
        damage::DamageRules,
        hit_receive::HitCallback,
    },
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{HitPacket, ObjectMessage};

const OWNER: [u16; 2] = [0x111, 10000];
const TARGET: [u16; 2] = [0x111, 10001];

/// 读取两份独立职业文档，技能与快捷键均走角色安装。
fn actor(a: &Archive, job: u8, level: u8) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [300., 300., 0.], 0, 0, 60, 1)?;
    p.runtime.network_identity = Some(OWNER);
    p.objects.install_scene(OWNER, false, [].into());
    p.install_skills(a, &[[3, 5], [35, level]])?;
    for (slot, id) in [(0, 3), (1, ID)] {
        let entries = &mut p.runtime.skill_input.entries;
        let source = entries
            .iter()
            .position(|v| *v == Some(id))
            .context("missing melee skill")?;
        entries.swap(slot, source);
    }
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 快捷键与 Z 分开采样，不直接伪造技能使用或跳过执行器。
fn step(p: &mut PlayerCharacter, t: i32, keys: [bool; 3]) -> Result<()> {
    let mut input = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    input.primary.set_key(b.shortcuts[0], keys[0]);
    input.primary.set_key(b.shortcuts[1], keys[1]);
    input.primary.set_key(b.keys[&4].key, keys[2]);
    let held = b.sample(&mut input, &mut p.runtime, true);
    p.update(t, &held, None)
}

/// 首次命中前和 STUCK 后均不得进入劫击。后续成功开窗后即使出现 STUCK 也不会关窗。
fn opening(p: &mut PlayerCharacter, command: bool) -> Result<()> {
    step(p, 1, [true, false, false])?;
    p.apply_local_notifications()?;
    assert_eq!(
        p.runtime.action.state.job::<GunnerState>(),
        Some(GunnerState::Windmill)
    );
    p.hit_notification(HitCallback::Attacker, true)?;
    let mp = p.usage.mp.value;
    step(p, 2, [false, true, false])?;
    p.apply_local_notifications()?;
    assert_eq!(
        p.runtime.action.state.job::<GunnerState>(),
        Some(GunnerState::Windmill)
    );
    assert_eq!(mp, p.usage.mp.value);
    step(p, 3, [false; 3])?;
    p.apply_local_notifications()?;
    p.hit_notification(HitCallback::Attacker, false)?;
    p.hit_notification(HitCallback::Attacker, true)?;
    assert!(p.runtime.skills.skills[&ID].enabled_for_state);
    step(p, 4, [false, !command, command])?;
    p.apply_local_notifications()?;
    assert_eq!(
        p.runtime.action.state.job::<GunnerState>(),
        Some(GunnerState::AirRaid)
    );
    assert!(mp > p.usage.mp.value);
    Ok(())
}

/// 通过实际碰撞通知取目标受击参数，拒绝把两个受击阶段写回攻击模板。
fn hit(p: &mut PlayerCharacter, a: &Archive, expected: [i32; 2]) -> Result<()> {
    let mut victim = actor(a, 5, 1)?;
    victim.runtime.network_identity = Some(TARGET);
    let packet = HitPacket {
        attacker: OWNER,
        target: TARGET,
        contact_x_bits: 300f32.to_bits(),
        contact_remaining: [300, 50, 20, 0, 10],
        stuck: false,
        random_seed: 123,
    };
    let result = receive_initial_character_hit(&packet, p, &mut victim, &DamageRules::load(a)?)?;
    assert!(result.received);
    let pending = victim.runtime.pending_request().context("missing fall")?;
    assert_eq!(pending.state.native_code(), 4);
    assert_eq!(&pending.arguments[2..], &[0, expected[0], expected[1]]);
    Ok(())
}

/// 女枪三段、男枪两段。手动改动脚本输入后检查首帧、分段攻击、主体动作和退出均按新值。
#[test]
fn at_ranger_sonic_columns() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (job, lv, command, changed, dir) in [
        (5, 1, false, false, 1),
        (2, 1, true, false, -1),
        (5, 8, true, true, -1),
        (2, 5, false, true, 1),
    ] {
        let mut p = actor(&a, job, lv)?;
        p.runtime.resources.facing = if dir == 1 {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        let skill = p.runtime.skills.skills.get_mut(&ID).unwrap();
        if changed {
            skill.data.static_data[..7].copy_from_slice(&[4, 320, 110, 9, 45, 99, 123]);
            for (col, v) in [(2, 801), (3, 61), (4, 31)] {
                skill.data.level_info[col][lv as usize - 1] = v;
            }
        }
        let s = skill.data.static_data.clone();
        let damage = skill.fixed_damage(2, Some(&mut p.skill_environment.modifier));
        let lift = [3, 4].map(|i| skill.level_data(i, lv.into(), None));
        opening(&mut p, command)?;
        assert_eq!(p.runtime.position()[0], 300 + dir * s[3]);
        assert_eq!(p.runtime.physics.axes[2].velocity, s[2] as f32);
        assert_eq!(p.runtime.resources.motions.attack.damage, damage as f32);
        assert_eq!(p.objects.effects.len(), usize::from(job == 5));
        let duration = p
            .runtime
            .resources
            .motions
            .getCurrentAnimation()
            .unwrap()
            .1
            .scaled_duration_ms();
        let mut resets = 0;
        for t in 5..=4 + duration + 20 {
            let h = &mut p.runtime.resources.motions.hit_history;
            h.objects.insert(101);
            h.objects.insert(102);
            h.repeat_times.insert(101, t);
            step(&mut p, t, [false; 3])?;
            let h = &p.runtime.resources.motions.hit_history;
            if h.objects.is_empty() {
                resets += 1;
                assert!(h.repeat_times.is_empty());
                assert_eq!(t - 4, duration / s[0] * resets);
            }
            if let Some(q) = p.runtime.pending_request() {
                // AD8720 对整段取整，逐帧播放分别取整。结束条件以主体完成位为准。
                assert!(p.runtime.resources.motions.getCurrentAnimation().unwrap().1.finished);
                assert_eq!(q.state, CharacterState::Jump);
                assert_eq!(q.arguments, [1, 0, s[4]]);
                p.apply_local_notifications()?;
                break;
            }
            p.apply_local_notifications()?;
        }
        assert_eq!(resets, s[0] - 1);
        assert_eq!(p.runtime.action.state, CharacterState::Jump);
        assert_eq!(p.runtime.action.jump_attack_limit, 1);
        assert!(!p.runtime.skills.skills[&ID].enabled_for_state);
        assert_ne!(lift[0], lift[1]);
    }
    Ok(())
}

/// 由实际 13 攻击接收器写入的受体倒地状态随计时器和列值变化。
#[test]
fn at_ranger_sonic_hit() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for stage in 0..=1usize {
        let mut p = actor(&a, 5, 1)?;
        opening(&mut p, false)?;
        let skill = p.runtime.skills.skills.get_mut(&ID).unwrap();
        skill.data.static_data[5 + stage] = 187 + stage as i32;
        skill.data.level_info[3 + stage][0] = 73 + stage as i32;
        let duration = p
            .runtime
            .resources
            .motions
            .getCurrentAnimation()
            .unwrap()
            .1
            .scaled_duration_ms();
        if stage == 1 {
            step(&mut p, 4 + duration / 3 + 1, [false; 3])?;
        }
        hit(&mut p, &a, [187 + stage as i32, 73 + stage as i32])?;
    }
    Ok(())
}

/// 由实际 05/19 通知重放技能，观察端没有本地开窗事件，不得代替控制席发送下一状态。
#[test]
fn at_ranger_sonic_peer() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let map = CNRDMap {
        tiles: vec![vec![[0; 14]; 80]],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for job in [5, 2] {
        let mut host = actor(&a, job, 4)?;
        let mut remote = actor(&a, job, 4)?;
        remote.runtime.controlling = false;
        remote.runtime.physics.locally_controlled = false;
        remote.objects.install_scene(OWNER, true, [].into());
        let mut states = Vec::new();
        for t in 1..1600 {
            if t == 3 {
                host.hit_notification(HitCallback::Attacker, false)?;
                remote.hit_notification(HitCallback::Attacker, false)?;
                assert!(!remote.runtime.skills.skills[&ID].enabled_for_state);
            }
            step(&mut host, t, [t == 1, t == 3, false])?;
            remote.update(t, &Default::default(), None)?;
            assert!(remote.runtime.pending_request().is_none());
            let mut out = vec![];
            host.apply_notifications(Some(&mut out))?;
            for m in out {
                let Some(packet) = ObjectMessage::decode(&m, [0; 2], OWNER, |_| None)? else {
                    continue;
                };
                if let ObjectMessage::State(ref req) = packet {
                    states.push(req.state);
                    if req.state == 38 {
                        assert!(req.arguments.is_empty());
                    }
                }
                assert!(remote.receive_object(packet, 0, &map, &mut None)?);
            }
            assert_eq!(host.runtime.action.state, remote.runtime.action.state);
            if t == 3 {
                assert_eq!(remote.runtime.action.state.native_code(), 38);
                let dup = StateRequest {
                    state: remote.runtime.action.state,
                    arguments: vec![],
                    priority: 0,
                    sent: true,
                };
                assert!(remote.receive_state(&dup).is_err());
                assert_eq!(
                    host.runtime.resources.motions.attack.damage,
                    remote.runtime.resources.motions.attack.damage
                );
                assert_eq!(host.objects.effects.len(), remote.objects.effects.len());
                host.runtime.pause_for_hit(75)?;
                remote.runtime.pause_for_hit(75)?;
                host.runtime
                    .resources
                    .motions
                    .hit_history
                    .objects
                    .insert(33);
            }
            if t == 78 {
                assert!(
                    host.runtime
                        .resources
                        .motions
                        .hit_history
                        .objects
                        .contains(&33)
                );
            }
            if host.runtime.action.state == CharacterState::Jump {
                break;
            }
        }
        assert_eq!(states, [19, 38, 6]);
    }
    Ok(())
}

/// 自动重读 PvP 表、武器切换和提前离房。旧房间的动作与命中重置不能在新房间延迟生效。
#[test]
fn at_ranger_sonic_pvp_exit() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for job in [2, 5] {
        let mut p = actor(&a, job, 1)?;
        let dungeon = p.runtime.skills.skills[&ID].level_data(2, 1, None);
        p.install_pvp_skills(&a, &table, &[])?;
        let skill = &p.runtime.skills.skills[&ID];
        assert_ne!(dungeon, skill.level_data(2, 1, None));
        let expected = skill.fixed_damage(2, Some(&mut p.skill_environment.modifier));
        let (_, chr) = dnf_pvf::character::Document::for_job(&a, job)?;
        p.change_weapon(&a, &chr, 3)?;
        opening(&mut p, false)?;
        assert_eq!(p.runtime.resources.motions.attack.damage, expected as f32);
        p.leave_room_objects(4)?;
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.ends_with("airraid.ani"))
        );
        let h = &mut p.runtime.resources.motions.hit_history;
        h.objects.insert(42);
        step(&mut p, 500, [false; 3])?;
        assert!(
            p.runtime
                .resources
                .motions
                .hit_history
                .objects
                .contains(&42)
        );
        assert!(p.runtime.pending_request().is_none());
    }
    Ok(())
}

/// 19 命中刚开窗和 38 离地后均可被击倒或死亡中断。不允许旧 35 的消息、附层和跳跃重放。
#[test]
fn at_ranger_sonic_interrupt() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for phase in [19, 38] {
        for dead in [false, true] {
            let mut p = actor(&a, 5, 1)?;
            if phase == 19 {
                step(&mut p, 1, [true, false, false])?;
                p.apply_local_notifications()?;
                p.hit_notification(HitCallback::Attacker, false)?;
                assert!(p.runtime.skills.skills[&ID].enabled_for_state);
            } else {
                opening(&mut p, false)?;
            }
            assert_eq!(p.runtime.action.state.native_code(), phase);
            let (state, arguments) = if dead {
                p.runtime.hp.value = 0;
                p.runtime.hp.dead = true;
                (CharacterState::Dead, vec![0])
            } else {
                (CharacterState::Damage, vec![4, 0, 0, 0, 1])
            };
            p.receive_state(&StateRequest {
                state,
                arguments,
                sent: true,
                priority: 3,
            })?;
            assert!(!p.runtime.skills.skills[&ID].enabled_for_state);
            assert!(
                !p.effects
                    .animations
                    .iter()
                    .any(|e| e.attached && e.path.ends_with("airraid.ani"))
            );
            assert!(
                p.receive_state(&StateRequest {
                    state: CharacterState::for_job(GunnerState::AirRaid),
                    arguments: vec![],
                    sent: true,
                    priority: 1,
                })
                .is_err()
            );
            assert_eq!(p.runtime.action.state, state);
            step(&mut p, 501, [false; 3])?;
            assert!(
                p.runtime
                    .pending_request()
                    .is_none_or(|q| q.state != CharacterState::Jump)
            );
        }
    }
    Ok(())
}
