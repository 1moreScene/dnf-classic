//! Citris-60 实际脚本、角色技能输入、05 和 15 的双实例回放。
use super::*;
use crate::{
    character::{StateRequest, equipment::EquipmentRules},
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{PassiveObjectPacket, StationaryObjectPacket};
use dnf_pvf::{character::Document, equipment::Catalog, parameter::EtcParameterDocument};

/// 只用安装目录中的原归档。
fn archive() -> Result<Archive> {
    crate::test_archive()
}

/// 两端共用身份，控制者经真实背包和武器入口发动技能。
fn actor(a: &Archive, local: bool, id: i32) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [300., 300., 0.], 0, 0, 60, 1)?;
    let owner = [0x111, 11];
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = local;
    p.runtime.physics.locally_controlled = local;
    p.objects.install_scene(owner, !local, [].into());
    p.install_skills(a, &[[id as u8, 4]])?;
    p.runtime.resources.facing = MovementDirection::Right;
    p.runtime.skill_input.entries[0] = Some(id);
    let s = &p.runtime.skills.skills[&id];
    for (item, amount) in s.consume_items(-1, s.data.maximum_level, None)? {
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 73,
                id: item as _,
                additional: amount as _,
                ..Default::default()
            });
    }
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 设备槽连续采样，按下沿和持续状态分开经过绑定与物件世界。
fn step(p: &mut PlayerCharacter, d: &mut BindingInputContext, now: i32, down: bool) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    d.primary.set_key(b.shortcuts[0], down);
    let held = b.sample(d, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()
}

/// 观察席从 05 进入原职业动作，不自行生成物件。
fn request(p: &mut PlayerCharacter, state: CharacterState, args: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args,
        priority: 1,
        sent: true,
    })
}

/// 改变创建席、数据或重复发送均不能增加实例。
fn stationary<const N: usize>(p: &mut PlayerCharacter, bytes: &[u8], now: i32) -> Result<()> {
    let packet = StationaryObjectPacket::<N>::decode_body(bytes)?;
    assert!(!p.receive_skill_object(packet.clone(), 1, now)?);
    let mut bad = packet.clone();
    bad.parameter += 1;
    assert!(!p.receive_skill_object(bad, 0, now)?);
    assert!(p.receive_skill_object(packet.clone(), 0, now)?);
    assert!(!p.receive_skill_object(packet, 0, now)?);
    Ok(())
}

/// 释放、真蓄力、提前松开与原定点/移动协议。两实例指向各自的 OBJ 和 ATK 副本。
#[test]
fn crusader_attack_inputs_and_peer() -> Result<()> {
    let a = archive()?;
    for (id, hold) in [
        (27, 0),
        (28, 0),
        (43, 0),
        (73, 0),
        (73, 400),
        (73, 3000),
        (74, 0),
        (81, 0),
    ] {
        let mut p = actor(&a, true, id)?;
        let mut d = BindingInputContext::default();
        let mut now = 1;
        step(&mut p, &mut d, now, true).with_context(|| format!("id {id}"))?;
        let state = p.runtime.action.state;
        if id == 43 {
            assert_eq!(state.job::<State>(), Some(State::BladeOfPureWhite));
            let skill = &p.runtime.skills.skills[&id];
            let m = &mut p.skill_environment.modifier;
            let info = &p.runtime.resources.motions.attack;
            assert_eq!(info.damage_bonus, skill.attack_percent(3, Some(m)) - 100);
            assert_eq!(
                info.hit_scale,
                (100 + skill.level_data(2, skill.level, Some(m))) as f32 * 0.01
            );
            continue;
        }
        let mut q = actor(&a, false, id)?;
        let args = match id {
            28 | 81 => {
                let s = &q.runtime.skills.skills[&id];
                let m = &mut q.skill_environment.modifier;
                Casting::arguments(
                    id,
                    s.casting_time(m),
                    if id == 28 {
                        s.static_data(0, Some(m))
                    } else {
                        -1
                    },
                    2,
                )
                .to_vec()
            }
            73 => vec![0],
            _ => vec![],
        };
        request(&mut q, state, args).with_context(|| format!("id {id} state {state:?}"))?;
        while p.objects.instances.is_empty() && now < 4000 {
            now += 10;
            step(&mut p, &mut d, now, now <= hold)
                .with_context(|| format!("id {id}, hold {hold}, now {now}"))?;
        }
        assert_eq!(p.objects.instances.len(), 1, "id {id}, state {state:?}");
        if CASTS.contains(&id) {
            request(&mut q, state, vec![1])?;
        }
        if id == 73 {
            let v = p.priest_actions.crusader_attacks.as_ref().unwrap().fraction;
            if hold == 0 {
                assert_eq!(v, 0);
            } else {
                if hold == 3000 {
                    assert_eq!(v, 100);
                } else {
                    assert!((1..100).contains(&v));
                }
                request(&mut q, state, vec![1])?;
            }
            request(&mut q, state, vec![2, v])?;
        }
        let mut wire = vec![];
        p.objects.publish_creations(0, &mut wire)?;
        assert_eq!(wire.len(), 1, "id {id}");
        let bytes = &wire[0].body;
        match id {
            27 => stationary::<18>(&mut q, bytes, now)?,
            28 => stationary::<24>(&mut q, bytes, now)?,
            73 => {
                let event = PassiveObjectPacket::decode_particle(bytes)?;
                let mut bad = event.clone();
                bad.data[0] ^= 1;
                assert!(!q.receive_spear_of_victory(bad, 0)?);
                assert!(q.receive_spear_of_victory(event.clone(), 0)?);
                assert!(!q.receive_spear_of_victory(event, 0)?);
            }
            74 => stationary::<0>(&mut q, bytes, now)?,
            81 => stationary::<14>(&mut q, bytes, now)?,
            _ => unreachable!(),
        }
        let first = &p.objects.instances[0];
        let copy = &q.objects.instances[0];
        assert_eq!(first.peer_id, copy.peer_id);
        assert_eq!(
            first.attack.as_ref().unwrap().damage,
            copy.attack.as_ref().unwrap().damage
        );
        let mut phases = BTreeSet::new();
        while !p.objects.instances.is_empty() && now < 16000 {
            let o = &p.objects.instances[0];
            phases.insert(o.received_state);
            now += 20;
            step(&mut p, &mut d, now, false)?;
            for event in p.objects.take_messages() {
                if event.opcode == dnf_protocol::peer::SET_STATE {
                    let packet = dnf_protocol::peer::SetStatePacket::decode_body(&event.body)?;
                    let current = &q.objects.instances[0];
                    assert_eq!(
                        current.accepts_crusader_state(packet.state, &packet.arguments),
                        Some(true)
                    );
                    q.objects.receive_object_state(&packet, now)?;
                    let copy = &q.objects.instances[0];
                    assert_eq!(
                        copy.accepts_crusader_state(packet.state, &packet.arguments),
                        Some(false)
                    );
                    assert_eq!(copy.received_state, p.objects.instances[0].received_state);
                    assert_eq!(
                        copy.attack.as_ref().unwrap().damage,
                        p.objects.instances[0].attack.as_ref().unwrap().damage
                    );
                }
            }
            assert!(q.objects.take_messages().is_empty());
        }
        if id == 81 {
            assert!(
                phases.is_superset(&BTreeSet::from([Some(2), Some(3), Some(4), Some(5)])),
                "{phases:?}"
            );
        }
        assert!(p.objects.instances.is_empty(), "id {id}, phases {phases:?}");
        q.leave_room_objects(now)?;
        q.place_in_scene(1, now, [300, 300])?;
        assert!(q.objects.instances.is_empty());
    }
    Ok(())
}

/// 五个武器槽、空手默认件和插地位都从当前技能表得数，决斗场切换后不沿用地下城的列。
#[test]
fn crusader_attack_weapon_table() -> Result<()> {
    let a = archive()?;
    let (_, doc) = Document::for_job(&a, 4)?;
    let empty = EquipmentRules::load(&a)?.collect(&a, &Catalog::load_runtime(&a)?, 4, &[])?;
    let table = Arc::new(
        EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?.pvp_equalization()?,
    );
    for id in ACTIVE {
        let mut p = actor(&a, true, id)?;
        for pvp in [false, true] {
            if pvp {
                p.install_pvp_skills(&a, &table, &[])?;
            }
            for kind in (0..5).chain([empty.weapon_index()?]) {
                p.change_weapon(&a, &doc, kind)?;
                for unarmed in [false, true] {
                    p.runtime.resources.motions.setCarryWeapon(!unarmed);
                    p.runtime
                        .refresh_availability(&crate::jobs::priest::CNPriest)?;
                    let s = &p.runtime.skills.skills[&id];
                    assert!(
                        s.enabled_for_state,
                        "skill {id}, weapon {kind}, unarmed {unarmed}"
                    );
                    use crate::skill::WeaponEffectType;
                    let magical = matches!(id, 43 | 73);
                    assert_eq!(
                        s.data.weapon_effect_type,
                        if magical {
                            WeaponEffectType::Magical
                        } else {
                            WeaponEffectType::None
                        }
                    );
                    let row = doc.weapon_skill_info.as_ref().unwrap()[kind]
                        .parameters
                        .map(|v| v as f32);
                    assert_eq!(p.skill_environment.weapon_multipliers, row);
                    assert_eq!(
                        p.runtime.resources.weapon_wav.len(),
                        doc.weapon_wav[kind].len()
                    );
                    let mut owner = p.skill_environment.owner();
                    owner.skill_mp_multiplier = 1.;
                    owner.cool_time_multiplier = 1.;
                    let mp = if magical { row[2] } else { 1. };
                    let cd = if magical { row[3] } else { 1. };
                    assert_eq!(
                        s.mp_cost(-1, Some(&mut owner))?,
                        (f64::from(s.mp_cost(-1, None)?) * f64::from(s.mp_cost_rate * mp)) as i32
                    );
                    assert_eq!(
                        s.cool_time(-1, Some(&mut owner))?,
                        (f64::from(s.cool_time(-1, None)?) * f64::from(cd)) as i32
                    );
                    let m = &mut p.skill_environment.modifier;
                    let state = BODY
                        .iter()
                        .find(|(n, _)| *n == id)
                        .map(|(_, s)| CharacterState::for_job(*s))
                        .unwrap_or(CharacterState::Casting);
                    let args = match id {
                        28 | 81 => Casting::arguments(
                            id,
                            s.casting_time(m),
                            if id == 28 {
                                s.static_data(0, Some(m))
                            } else {
                                -1
                            },
                            2,
                        )
                        .to_vec(),
                        73 => vec![0],
                        _ => vec![],
                    };
                    request(&mut p, state, args)?;
                    let s = &p.runtime.skills.skills[&id];
                    let m = &mut p.skill_environment.modifier;
                    if id == 43 {
                        assert_eq!(
                            p.runtime.resources.motions.attack.damage_bonus,
                            s.attack_percent(3, Some(m)) - 100
                        );
                    } else {
                        let (value, bytes) = p
                            .priest_actions.crusader_attacks
                            .as_ref()
                            .unwrap()
                            .payload(id, &p.runtime, m)?;
                        let (want, len) = match id {
                            27 => (s.level_data(0, s.level, Some(m)), 18),
                            28 => (s.fixed_damage(0, Some(m)), 24),
                            73 => (s.static_data(2, Some(m)), 11),
                            74 => (s.fixed_damage(1, Some(m)), 0),
                            81 => (s.fixed_damage(0, Some(m)), 14),
                            _ => unreachable!(),
                        };
                        assert_eq!((value, bytes.len()), (want, len));
                    }
                    request(&mut p, CharacterState::Standing, vec![])?;
                }
            }
        }
    }
    Ok(())
}

/// 43 的强制学习前后经同一普攻按键、技能键进入。离手依旧使用对应强制表。
#[test]
fn crusader_attack_cancel() -> Result<()> {
    let a = archive()?;
    for (learned, placed) in [(false, false), (true, false), (true, true)] {
        let mut p = actor(&a, true, 43)?;
        if learned {
            p.install_skills(&a, &[[43, 5], [44, 1]])?;
        }
        p.runtime.skill_input.entries[0] = Some(43);
        p.runtime.resources.motions.setCarryWeapon(!placed);
        let mut d = BindingInputContext::default();
        let x = p.skill_environment.bindings.keys[&5].key;
        d.primary.set_key(x, true);
        step(&mut p, &mut d, 1, false)?;
        d.primary.set_key(x, false);
        step(&mut p, &mut d, 11, false)?;
        assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
        step(&mut p, &mut d, 21, true)?;
        assert_eq!(
            p.runtime.action.state,
            if learned {
                CharacterState::for_job(State::BladeOfPureWhite)
            } else {
                CharacterState::NormalAttack
            }
        );
        if learned {
            let mut target = actor(&a, false, 43)?;
            let n = p.objects.effects.len();
            p.runtime.resources.motions.attack.hit_scale *= 5.;
            p.crusader_impact(
                [1, 88],
                [400, 320, 0],
                130,
                crate::combat::target_kind::TargetKind::Normal,
                Some(target.runtime.damage.recovery),
                &mut target.runtime.damage,
            )?;
            assert_eq!(p.objects.effects.len(), n + 2);
            assert_eq!(p.objects.effects[n].scale, p.objects.effects[n + 1].scale);
            assert!(
                p.objects.effects[n..n + 2]
                    .iter()
                    .all(|fx| fx.follow_target == Some([1, 88]))
            );
            let longer = p.objects.effects[n].animation.clip.duration_ms();
            p.crusader_impact(
                [1, 89],
                [400, 320, 20],
                130,
                crate::combat::target_kind::TargetKind::Normal,
                None,
                &mut target.runtime.damage,
            )?;
            assert!(
                p.objects.effects[n + 2..n + 4]
                    .iter()
                    .all(|fx| fx.follow_offset.is_none())
            );
            assert!(longer > p.objects.effects[n + 2].animation.clip.duration_ms());
            assert_eq!(
                p.objects.effects[n + 1].animation.clip.duration_ms(),
                p.objects.effects[n + 3].animation.clip.duration_ms()
            );
        }
    }
    Ok(())
}

/// 弱引用由每名施放者独立持有，只有已命中且收到准确 1A 的副本能修改敌对关系。
#[test]
fn crusader_attack_contrition() -> Result<()> {
    use crate::{
        combat::target_kind::TargetKind,
        skill::{SkillDataSource, SkillModification},
    };
    use dnf_protocol::peer::SkillEffectPacket;
    let a = archive()?;
    let mut p = actor(&a, true, 74)?;
    let mut q = actor(&a, false, 74)?;
    let mut target = actor(&a, false, 43)?;
    let mut other = actor(&a, false, 43)?;
    let key = [1, 88];
    for (actor, target) in [(&mut p, &mut target), (&mut q, &mut other)] {
        let slot = &mut actor.skill_environment.modifier.slots[9];
        slot.equipment.push(SkillModification {
            job: 4,
            skill: 74,
            index: 2,
            amount: 1000,
            operation: 0,
            mode: 14,
            source: SkillDataSource::LevelInfo,
        });
        slot.appendage.push(SkillModification {
            job: 4,
            skill: 74,
            index: 3,
            amount: 80,
            operation: 0,
            mode: 14,
            source: SkillDataSource::LevelInfo,
        });
        request(
            actor,
            CharacterState::for_job(State::HammerOfContrition),
            vec![],
        )?;
        actor.crusader_impact(
            key,
            [390, 300, 0],
            120,
            TargetKind::Normal,
            Some(target.runtime.damage.recovery),
            &mut target.runtime.damage,
        )?;
    }
    let local = &target.runtime.damage;
    assert!(local.enemy_relation(1, 1, false));
    assert!(!local.enemy_relation(1, 0, true));
    assert!(local.enemy_relation(1, 200, false));
    assert!(!other.runtime.damage.contrite());
    let wire = p.objects.take_messages();
    let packet = SkillEffectPacket::<8>::decode_body(&wire[0].body)?;
    let mut bad = packet.clone();
    bad.data[4] ^= 1;
    assert!(!q.receive_contrition(bad));
    assert!(q.receive_contrition(packet.clone()));
    assert!(!q.receive_contrition(packet));
    assert!(q.objects.take_messages().is_empty());
    assert!(other.runtime.damage.contrite());
    q.leave_room_objects(2)?;
    assert!(!other.runtime.damage.contrite());
    p.leave_room_objects(3)?;
    assert!(!local.contrite());
    Ok(())
}

/// 6A6CF0 斜面两侧与纵深边界共用一张脚点表，耐久损毁先消散再回收。
#[test]
fn crusader_attack_wall() -> Result<()> {
    use crate::{
        character::{equipment_effects::AuraActor, pull::PullActor},
        combat::target_kind::TargetKind,
    };
    let a = archive()?;
    for dir in [-1, 1] {
        let mut p = actor(&a, true, 27)?;
        p.runtime.resources.facing = if dir == 1 {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        let mut d = BindingInputContext::default();
        let mut now = 1;
        step(&mut p, &mut d, now, true)?;
        while !p.objects.has_deflect_pull() && now < 3000 {
            now += 20;
            step(&mut p, &mut d, now, false)?;
        }
        assert!(p.objects.has_deflect_pull());
        assert!(p.needs_pull_targets());
        let wall = &p.objects.instances[0];
        assert!(wall.player_guard());
        let [x, y, _] = wall.position();
        let s = &p.runtime.skills.skills[&27];
        let half = s.static_data(1, None) / 2;
        let depth = s.static_data(2, None) / 2;
        let cap = s.static_data(3, None);
        let points = [
            [x - 2 * dir * depth, y + depth, 0],
            [x + dir * (half + 1), y, 0],
            [x, y, cap + 1],
            [x, y + depth + 1, 0],
            [x, y, 0],
        ];
        let targets = points
            .into_iter()
            .enumerate()
            .map(|(i, position)| PullActor {
                point: AuraActor {
                    identity: [4, i as u16],
                    position,
                    team: 1,
                    excluded: false,
                },
                kind: TargetKind::Normal,
                fixture: i == 4,
            })
            .collect::<Vec<_>>();
        let mut pulled = vec![];
        p.collect_pulls(now, &targets, &mut pulled);
        assert!(pulled.is_empty());
        p.collect_pulls(now + 1000, &targets, &mut pulled);
        assert_eq!(pulled, vec![([4, 0], [dir * half, 0])]);
        let wall = &mut p.objects.instances[0];
        let hp = wall.hp.unwrap();
        wall.damage_contact_from(None, hp, [x, y, 0], false, now)?;
        step(&mut p, &mut d, now + 20, false)?;
        let wall = &p.objects.instances[0];
        assert_eq!(wall.received_state, Some(3));
        assert!(!wall.player_guard() && !p.objects.has_deflect_pull());
        assert!(!p.needs_pull_targets());
    }
    Ok(())
}

/// 物件世界和 +424 共用战场活动表。同一房间有施法者、队友及两名不同方向的敌人。
fn install(p: &mut PlayerCharacter, entries: &[(u16, i32, [i32; 3], bool, bool)]) {
    use crate::{
        action::{Candidate, Key, Kind},
        passive_object::{HoldTarget, NativeTarget},
    };
    let owner = p.runtime.network_identity.unwrap();
    let target = |id, team, position, right, alive| Candidate {
        key: Key::Character(id),
        network: Some(id),
        kind: Kind::Character(0),
        team: Some(team),
        position,
        right,
        alive,
        level: 60,
        hp: Some(if alive { 100 } else { 0 }),
        max: Some(100),
        mp: None,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    let mut list = vec![target(owner, 0, p.runtime.position(), true, true)];
    for &(id, team, pos, right, alive) in entries {
        list.push(target([owner[0], id], team, pos, right, alive));
    }
    let mut holds = vec![];
    let mut native = vec![];
    for &candidate in &list {
        let height = p.runtime.height;
        holds.push(HoldTarget {
            key: candidate.key,
            height,
            hittable: candidate.alive,
            grabbable: true,
            grabbable_without_flag: true,
        });
        native.push(NativeTarget {
            candidate,
            height,
            state: 0,
            grabbable: true,
            sleeping: false,
        });
    }
    p.objects.hold_targets = holds.into();
    p.objects
        .install_scene(owner, !p.runtime.controlling, list.into());
    p.objects.install_native_targets(native.into());
}

/// 6B21E0 主端命中、未命中和无效队伍，6B2520 远端按 1A 偏移同步一次。下落结束释放双方。
#[test]
fn crusader_attack_spear_target() -> Result<()> {
    use dnf_protocol::peer::SkillEffectPacket;
    let a = archive()?;
    let mut p = actor(&a, true, 73)?;
    let mut q = actor(&a, false, 73)?;
    let mut d = BindingInputContext::default();
    let pos = [420, 300, 0];
    for player in [&mut p, &mut q] {
        install(
            player,
            &[
                (12, 0, pos, false, true),
                (13, 1, pos, false, true),
                (14, 1, pos, false, false),
            ],
        );
    }
    let mut now = 1;
    step(&mut p, &mut d, now, true)?;
    let state = p.runtime.action.state;
    request(&mut q, state, vec![0])?;
    request(&mut q, state, vec![2, 0])?;
    while p.objects.instances.is_empty() && now < 3000 {
        now += 10;
        step(&mut p, &mut d, now, false)?;
    }
    let mut wire = vec![];
    p.objects.publish_creations(0, &mut wire)?;
    assert!(q.receive_spear_of_victory(PassiveObjectPacket::decode_particle(&wire[0].body)?, 0)?);
    let o = &mut p.objects.instances[0];
    assert!(!o.spear_accepts_contact(true));
    assert!(o.spear_accepts_contact(false));
    let id = [0x111, 13];
    for key in [[0x111, 12], [0x111, 14], [0x111, 15], id, id] {
        o.pin_spear_target(key);
    }
    let msgs = p.objects.take_messages();
    assert_eq!(msgs.len(), 1);
    let packet = SkillEffectPacket::<8>::decode_body(&msgs[0].body)?;
    let mut bad = packet.clone();
    bad.data[7] ^= 1;
    let copy = &mut q.objects.instances[0];
    assert!(!copy.spear_accepts_contact(false));
    assert!(!copy.receive_spear_target(bad));
    assert!(copy.receive_spear_target(packet.clone()));
    assert!(!copy.receive_spear_target(packet));
    assert!(q.objects.take_messages().is_empty());
    assert_eq!(p.wave_hold(id), Some(Some(pos)));
    assert_eq!(p.wave_hold(id), q.wave_hold(id));
    assert!(p.body_hold([0x111, 12]).is_none());
    let mut moved = false;
    while p.body_hold(id).is_some() && now < 12000 {
        now += 20;
        step(&mut p, &mut d, now, false)?;
        q.update(now, &Default::default(), None)?;
        if let Some(Some(point)) = p.wave_hold(id) {
            assert_eq!(point[1..], pos[1..]);
            moved |= point[0] != pos[0];
        }
    }
    assert!(moved && p.body_hold(id).is_none());
    q.place_in_scene(1, now, [300, 300])?;
    assert!(q.body_hold(id).is_none());
    Ok(())
}

/// 6A89F0 正面、背面、受体原点、半径、同队和生命状态互相独立。
#[test]
fn crusader_attack_globe_targets() -> Result<()> {
    use crate::{action::Key, passive_object::NativeTargetAction};
    let a = archive()?;
    let mut p = actor(&a, true, 28)?;
    let mut d = BindingInputContext::default();
    install(&mut p, &[]);
    let mut now = 1;
    step(&mut p, &mut d, now, true)?;
    while p.objects.instances.is_empty() && now < 3000 {
        now += 10;
        step(&mut p, &mut d, now, false)?;
    }
    let r = p.runtime.skills.skills[&28].static_data(2, None) / 2;
    let layers = &p.objects.instances[0].attached;
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].clock.flip_type, None);
    assert_eq!(layers[1].clock.flip_type, Some(3));
    assert!(layers[1].ground && !layers[1].clock.detach_on_finish);
    assert_eq!(layers[1].layer, 0);
    let mut targets = vec![];
    while !p.objects.instances.is_empty() && now < 12000 {
        let [x, y, _] = p.objects.instances[0].position();
        install(
            &mut p,
            &[
                (12, 1, [x - 10, y, 0], true, true),
                (13, 1, [x + 10, y, 0], false, true),
                (14, 1, [x - 10, y, 0], false, true),
                (15, 1, [x + 10, y, 0], true, true),
                (16, 1, [x, y + r + 1, 0], true, true),
                (17, 1, [x, y, 0], false, false),
                (18, 0, [x, y, 0], true, true),
                (19, 1, [x, y + r, 0], true, true),
            ],
        );
        now += 10;
        step(&mut p, &mut d, now, false)?;
        for (_, v) in p.objects.take_native_target_commands() {
            let NativeTargetAction::TryActiveStatus { slot, .. } = v.action else {
                continue;
            };
            assert_eq!(slot.status, 3);
            assert_eq!(
                slot.duration,
                p.runtime.skills.skills[&28].level_data(4, 4, None)
            );
            targets.push(v.target);
        }
    }
    assert_eq!(targets, [12, 13, 19].map(|n| Key::Character([0x111, n])));
    Ok(())
}

/// 76AD23 在法阵完成前和多段攻击时分别按跳跃。未进入状态三时不得补出持续段。
#[test]
fn crusader_attack_judgement_break() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = archive()?;
    for phase in [2, 3] {
        let mut p = actor(&a, true, 81)?;
        let mut d = BindingInputContext::default();
        let mut now = 1;
        step(&mut p, &mut d, now, true)?;
        while !p
            .objects
            .instances
            .iter()
            .any(|o| o.received_state == Some(phase))
            && now < 5000
        {
            now += 10;
            step(&mut p, &mut d, now, false)?;
        }
        assert!(p.priest_actions.crusader_attacks.as_ref().unwrap().channelling);
        let key = p.skill_environment.bindings.keys[&(LogicalKey::Jump as i32)].key;
        d.primary.set_key(key, true);
        now += 10;
        step(&mut p, &mut d, now, false)?;
        d.primary.set_key(key, false);
        assert!(!p.priest_actions.crusader_attacks.as_ref().unwrap().channelling);
        let mut states = BTreeSet::new();
        while !p.objects.instances.is_empty() && now < 12000 {
            states.insert(p.objects.instances[0].received_state);
            now += 20;
            step(&mut p, &mut d, now, false)?;
        }
        assert!(
            states.contains(&Some(4)) && states.contains(&Some(5)),
            "{states:?}"
        );
        if phase == 2 {
            assert!(!states.contains(&Some(3)));
        }
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 7699DA 的指令模式只持续按住最后的技能键。跨命中停顿松键不得倒退前后两组动作时钟。
#[test]
fn crusader_attack_spear_command() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = archive()?;
    for pause in [false, true] {
        let mut p = actor(&a, true, 73)?;
        let mut d = BindingInputContext::default();
        let mut now = 10;
        for button in [LogicalKey::Right, LogicalKey::Up] {
            let key = p.skill_environment.bindings.keys[&(button as i32)].key;
            d.primary.set_key(key, true);
            step(&mut p, &mut d, now, false)?;
            d.primary.set_key(key, false);
            now += 20;
            step(&mut p, &mut d, now, false)?;
            now += 20;
        }
        let key = p.skill_environment.bindings.keys[&(LogicalKey::Skill as i32)].key;
        d.primary.set_key(key, true);
        step(&mut p, &mut d, now, false)?;
        assert_eq!(
            p.runtime.action.state.job::<State>(),
            Some(State::SpearOfVictory)
        );
        while p.priest_actions.crusader_attacks.as_ref().unwrap().phase == 0 && now < 3000 {
            now += 10;
            step(&mut p, &mut d, now, false)?;
        }
        assert_eq!(p.priest_actions.crusader_attacks.as_ref().unwrap().phase, 1);
        let start = now;
        let ms = p.runtime.skills.skills[&73].static_data(0, None);
        let mut prior = 0.;
        while now - start < ms / 2 {
            now += 10;
            step(&mut p, &mut d, now, false)?;
            let next = p.priest_actions.crusader_attacks.as_ref().unwrap().hold(&p.runtime);
            assert!(next.active && next.progress >= prior);
            prior = next.progress;
        }
        assert!(prior > 0. && prior < 1.);
        if pause {
            p.runtime.pause_for_hit(50)?;
        }
        d.primary.set_key(key, false);
        while p.objects.instances.is_empty() && now - start < ms + 2000 {
            now += 10;
            step(&mut p, &mut d, now, false)?;
        }
        let attack = p.priest_actions.crusader_attacks.as_ref().unwrap();
        assert_eq!(attack.phase, 2);
        assert!((1..100).contains(&attack.fraction));
        assert_eq!(p.objects.instances[0].definition.index, 24022);
    }
    Ok(())
}

/// 阶段二、三重复出手均拒收。随后五百毫秒仍由原物件引导，合法中断才结束。
#[test]
fn crusader_judgement_rejected_release_keeps_channel() -> Result<()> {
    let a = archive()?;
    for phase in [2, 3] {
        let mut p = actor(&a, true, JUDGEMENT_SKILL)?;
        let mut d = BindingInputContext::default();
        let mut now = 1;
        step(&mut p, &mut d, now, true)?;
        while !p.objects.instances.iter().any(|o| o.received_state == Some(phase)) && now < 5000 {
            now += 10;
            step(&mut p, &mut d, now, false)?;
        }
        assert!(now < 5000);
        let id = p.objects.instances[0].id;
        let attached = p.effects.snapshot_layers();
        let timer = p.runtime.resources.GetStateTimer();
        let err = request(&mut p, CharacterState::Casting, vec![1]).unwrap_err();
        assert_eq!(err.to_string(), "duplicate cast release");
        assert_eq!(p.runtime.resources.GetStateTimer(), timer);
        assert_eq!(p.effects.snapshot_layers(), attached);
        for t in (now..=now + 500).step_by(10) {
            if t != now {
                step(&mut p, &mut d, t, false)?;
            }
            let s = p.priest_actions.crusader_attacks.as_ref().unwrap();
            assert!(s.channelling);
            assert_eq!(s.judgement, Some(id));
            assert_eq!(p.objects.instances[0].received_state, Some(phase));
        }
        request(&mut p, CharacterState::Standing, vec![])?;
        assert!(!p.priest_actions.crusader_attacks.as_ref().unwrap().channelling);
    }
    Ok(())
}
