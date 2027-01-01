//! 武神强踢在控制席和观察席共用实际指令、状态、场景对象及命中消费者。
use super::*;
use crate::{
    character::{StateRequest, input::LogicalKey, skill_use::SkillShortcut},
    combat::{
        character_hit::receive_initial_character_hit, damage::DamageRules, target_kind::TargetKind,
    },
    input::BindingInputContext,
};
use dnf_protocol::peer::{
    CHANGE_SKILL_EFFECT, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, HitPacket,
};
const OWNER: [u16; 2] = [0x111, 7];

/// 与游戏运行时共用同一份 PVF。
fn archive() -> Result<Archive> {
    crate::test_archive()
}

/// 保留武神实际职业允许位，把 71 绑到第一个快捷键，并按 15h 的来源登记对象场景。
fn actor(pvf: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 1, [400., 230., 0.], 0, 0, 60, 2)?;
    p.install_skills(pvf, &[[71, 1]])?;
    let slots = &mut p.runtime.skill_input.entries;
    let slot = slots
        .iter()
        .position(|&id| id == Some(SKILL))
        .context("missing StrongestLowKick shortcut")?;
    slots.swap(0, slot);
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.runtime.resources.facing = MovementDirection::Right;
    p.objects.install_scene(OWNER, remote, [].into());
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    Ok(p)
}

/// 使用实际 05h 接收路径；不修改职业对象内部的阶段。
fn enter(p: &mut PlayerCharacter, stage: i32) -> Result<()> {
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(FighterState::StrongestLowKick),
        arguments: vec![stage],
        priority: 1,
        sent: true,
    })
}

/// 保留设备的前一帧按下位，真实区分按住、松开、追加输入。
fn step(
    p: &mut PlayerCharacter,
    d: &mut BindingInputContext,
    t: i32,
    key: Option<i32>,
) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    for &k in b.keys.values().map(|v| &v.key).chain([&b.shortcuts[0]]) {
        d.primary.set_key(k, key == Some(k));
    }
    let held = b.sample(d, &mut p.runtime, true);
    p.update(t, &held, None)
}

/// 直接比较测试机执行 6F5883、6E2251、6D9070 和 655160 所得每一级的写回参数。
#[test]
fn fighter_striker_strongest_original() -> Result<()> {
    let pvf = archive()?;
    let native: serde_json::Value = serde_json::from_slice(&std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/pvf-script/evidence/striker-kick.json"),
    )?)?;
    let mut p = actor(&pvf, true)?;
    let rows = native["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 20);
    for row in rows {
        let rank = row["rank"].as_u64().unwrap() as u8;
        p.install_skills(&pvf, &[[71, rank]])?;
        enter(&mut p, 0)?;
        assert!(p.runtime.skill_effects.ungrabbable);
        let kick = &p.profession.fighter().unwrap().strongest;
        let mut stamp = kick.packet(&p.runtime);
        stamp.identity = [dnf_protocol::peer::passive_network(1), u16::from(rank)];
        assert_eq!(stamp.parameter, row["radius"].as_i64().unwrap() as i32);
        assert!(p.receive_fighter_stationary(stamp, 1)?);
        assert_eq!(
            p.objects.instances.last().unwrap().body_scale().to_bits(),
            row["scale_bits"].as_u64().unwrap() as u32
        );
        enter(&mut p, 1)?;
        assert!(p.runtime.skill_effects.ungrabbable);
        let charge = p
            .profession.fighter()
            .unwrap()
            .strongest
            .charge
            .as_ref()
            .unwrap();
        assert_eq!(charge.limit, row["limit"].as_i64().unwrap() as i32);
        assert_eq!(
            charge.slow.aura.radius,
            row["slow"][0].as_i64().unwrap() as i32
        );
        assert_eq!(
            -charge.slow.aura.change.value,
            row["slow"][1].as_f64().unwrap() as f32
        );
        for (i, rate) in charge.rates.iter().enumerate() {
            assert_eq!(*rate, row["slow"][2 + i].as_f64().unwrap() as f32);
        }
        for sample in row["speeds"].as_array().unwrap() {
            let speed = sample["speed"].as_u64().unwrap() as u16;
            let packet = SkillEffectPacket {
                identity: OWNER,
                skill: 71,
                data: speed.to_le_bytes(),
            };
            assert!(p.receive_strongest_speed(SkillEffectPacket::decode_body(
                &packet.message().body
            )?)?);
            let mut layers = p
                .effects
                .animations
                .iter()
                .filter(|a| a.attached && a.path.contains("strongestlowkick"))
                .peekable();
            assert!(layers.peek().is_some());
            assert!(
                layers.all(|a| a.animation.speed_percent == p.runtime.resources.animation_percent)
            );
            let kick = &p.profession.fighter().unwrap().strongest;
            let pull = &kick.charge.as_ref().unwrap().pull;
            assert_eq!(serde_json::json!(pull.speed), sample["pull"]);
            assert_eq!(
                p.runtime.movement.rate_multipliers[0].to_bits(),
                sample["multiplier_bits"].as_u64().unwrap() as u32
            );
            for (i, mut timer) in kick.visual.timers.clone().into_iter().enumerate() {
                let interval = sample["periods"][i].as_i64().unwrap() as i32;
                assert!(timer.isOnEvent(0));
                assert!(!timer.isOnEvent(interval - 1));
                assert!(timer.isOnEvent(interval));
            }
        }
        enter(&mut p, 2)?;
        assert!(p.runtime.skill_effects.ungrabbable);
        assert_eq!(
            p.runtime.resources.motions.attack.damage,
            row["damage"].as_i64().unwrap() as f32
        );
        p.leave_room_objects(0)?;
        assert!(!p.runtime.skill_effects.ungrabbable);
        p.objects.reset_for_room();
        p.objects.install_scene(OWNER, true, [].into());
    }
    Ok(())
}

/// 蓄力中换六种武器配置，按实际 EQU 叠加、卸下觉醒等级，终结仍用专用 ATK 与命中停顿。
#[test]
fn fighter_striker_strongest_weapons() -> Result<()> {
    use crate::character::equipment::EquipmentRules;
    use dnf_protocol::player::EquippedItem;
    use dnf_pvf::{character::Document, equipment::Catalog};
    let pvf = archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let (_, doc) = Document::for_job(&pvf, 1)?;
    let mut p = actor(&pvf, false)?;
    let learned = [[34, 1], [71, 1]];
    p.install_skills(&pvf, &learned)?;
    let base = p.runtime.attributes.clone();
    let mut speeds = std::collections::BTreeSet::new();
    for (id, shoe, rank) in [
        (0, 0, 1),
        (29001, 0, 1),
        (29300, 0, 1),
        (29600, 0, 1),
        (29900, 0, 1),
        (30200, 0, 1),
        (29101, 0, 2),
        (29350, 0, 2),
        (29699, 0, 2),
        (29998, 0, 2),
        (30268, 0, 2),
        (30268, 19657, 3),
        (0, 19673, 2),
        (0, 0, 1),
    ] {
        enter(&mut p, 0)?;
        enter(&mut p, 1)?;
        let pivot = p.profession.fighter().unwrap().strongest.radius;
        let items = [(9, id), (14, shoe)]
            .into_iter()
            .filter(|&(_, id)| id != 0)
            .map(|(slot, id)| EquippedItem {
                slot,
                id,
                additional: 0,
                attribute: 0,
                durability: 1,
                look: 0,
                enchant: 0,
                enhance_type: 0,
                enhance_value: 0,
                avatar_sockets: vec![],
            })
            .collect::<Vec<_>>();
        for item in &items {
            assert!(crate::inventory::meets_equip_requirements(
                &catalog.0[&item.id],
                item.durability,
                |k| Ok(p.runtime.skills.skills.get(&k).map(|s| s.level))
            )?);
        }
        let mut eq = rules.collect(&pvf, &catalog, 1, &items)?;
        p.change_weapon(&pvf, &doc, eq.weapon_index()?)?;
        eq.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&pvf, &learned, &eq.common.skills)?;
        eq.install_motion_layers(&pvf, &catalog, &mut p.runtime.resources)?;
        eq.refresh_mastery(&mut p)?;
        eq.install_attacks(&mut p.runtime.resources);
        eq.install_wear(&mut p.runtime, &doc)?;
        let mut stats = base.clone();
        eq.apply(&mut stats)?;
        p.apply_growth_attributes(stats)?;
        p.on_attributes_changed(true, false)?;
        assert!(p.charging_strongest());
        assert_eq!(p.profession.fighter().unwrap().strongest.radius, pivot);
        enter(&mut p, 2)?;
        let r = &p.runtime;
        let skill = &r.skills.skills[&SKILL];
        assert_eq!(skill.level, rank, "{id} {shoe}");
        assert_eq!(
            skill.data.weapon_effect_type,
            crate::skill::WeaponEffectType::None
        );
        assert_eq!(skill.data.durability_decrease_rate, Some(200));
        assert_eq!(
            skill.mp_cost(-1, Some(&mut p.skill_environment.owner()))?,
            skill.mp_cost(rank, None)?
        );
        assert_eq!(
            skill.cool_time(-1, Some(&mut p.skill_environment.owner()))?,
            120000
        );
        let atk = &r.resources.motions.attack;
        assert_eq!(atk.damage, [22033., 24130., 26321.][rank as usize - 1]);
        // 45BFE5 跳过武器。两双板甲鞋给 +358 加 0.020，再由 174 的未精通列减去 0.075。
        let (attribute, pause) = match shoe {
            0 => (1.0_f32, 50),
            19657 | 19673 => (0.945_f32, 52),
            _ => unreachable!(),
        };
        assert_eq!(
            r.resources.attack_hit_pause_attribute, attribute,
            "{id} {shoe}"
        );
        assert_eq!(
            (atk.hit_integer, atk.hit_scale, atk.hit_wav.as_str()),
            (pause, 1.5, "R_ASTORM_HIT"),
            "{id} {shoe}"
        );
        assert_eq!(r.movement.rate_sources, [3, 3]);
        let (key, body) = r.resources.current_motion().unwrap();
        assert_eq!(key.index, 30);
        let frames = body
            .clip
            .frames
            .iter()
            .enumerate()
            .filter_map(|(i, f)| (!f.attack_boxes.is_empty()).then_some(i))
            .collect::<Vec<_>>();
        assert_eq!(frames, [3, 4]);
        for frame in 0..body.clip.frames.len() {
            assert_eq!(
                r.resources.motions.weapon_attack_extent(key, frame, false),
                0
            );
        }
        assert_eq!(
            r.movement.animation_rate,
            r.attributes.attack_speed_without_weapon()?
        );
        assert_eq!(
            r.movement.animation_rate,
            r.resources.attributes.jump_attack_speed
        );
        speeds.insert(r.resources.attributes.attack_speed);
    }
    assert!(speeds.len() > 1);
    Ok(())
}

/// 分别以原指令和快捷键发动，验证五块无色、一次 MP、冷却、提前松键、追加与主动出脚。
#[test]
fn fighter_striker_strongest_input() -> Result<()> {
    let pvf = archive()?;
    for command in [false, true] {
        let mut p = actor(&pvf, false)?;
        let b = &p.skill_environment.bindings;
        let key = |k: LogicalKey| b.keys[&(k as i32)].key;
        let up = key(LogicalKey::Up);
        let down = key(LogicalKey::Down);
        let finish = key(LogicalKey::Skill);
        let attack = key(LogicalKey::Attack);
        let shortcut = b.shortcuts[0];
        let mut d = BindingInputContext::default();
        step(&mut p, &mut d, 0, None)?;
        let before = p.usage.mp.value;
        let keys = if command {
            vec![up, up, down, down, finish]
        } else {
            vec![shortcut]
        };
        for (i, k) in keys.into_iter().enumerate() {
            let t = i as i32 * 40 + 10;
            step(&mut p, &mut d, t, Some(k))?;
            p.apply_local_notifications()?;
            step(&mut p, &mut d, t + 20, None)?;
            p.apply_local_notifications()?;
        }
        assert!(
            StrongestLowKick::handles(p.runtime.action.state),
            "command={command} {:?}",
            p.runtime.action.state
        );
        assert!(p.runtime.skills.skills[&SKILL].isInCoolTime(200));
        let after = p.usage.mp.value;
        assert!(after < before);
        let payment = p
            .skill_environment
            .inventory
            .take_request()
            .context("missing cube debit")?;
        assert_eq!(
            (payment.len(), payment[0].id, payment[0].amount),
            (1, 3037, 5)
        );
        let mut entered = None;
        let mut faster = false;
        for t in (200..=3000).step_by(10) {
            let key = if p.charging_strongest() {
                assert!(matches!(
                    p.skill_shortcut(SKILL).0,
                    SkillShortcut::InputOnly
                ));
                let age = t - *entered.get_or_insert(t);
                match age {
                    0 => Some(finish),
                    100 | 300 => Some(attack),
                    200 | 400 => Some(shortcut),
                    1200 => Some(finish),
                    _ => None,
                }
            } else {
                None
            };
            step(&mut p, &mut d, t, key)?;
            let mut out = vec![];
            p.apply_notifications(Some(&mut out))?;
            for msg in out.iter().filter(|m| m.opcode == CHANGE_SKILL_EFFECT) {
                let n = SkillEffectPacket::<2>::decode_body(&msg.body)?;
                faster |= u16::from_le_bytes(n.data) > 100;
            }
            if p.profession.fighter().unwrap().strongest.stage == Some(KickStage::Kick) {
                assert_eq!(Some(t - 1200), entered);
                break;
            }
        }
        assert!(faster);
        assert_eq!(p.profession.fighter().unwrap().strongest.stage, Some(KickStage::Kick));
        assert!(p.skill_environment.inventory.take_request().is_none());
        assert!(p.usage.mp.value >= after);
        assert!(!p.charging_strongest());
    }
    Ok(())
}

/// 左右朝向真实 15、17 回放，验证物件、翻转、身份、跨帧、接收端及换房注销。
#[test]
fn fighter_striker_strongest_stamp() -> Result<()> {
    let pvf = archive()?;
    for right in [false, true] {
        let mut p = actor(&pvf, false)?;
        let mut q = actor(&pvf, true)?;
        for a in [&mut p, &mut q] {
            a.runtime.resources.facing = if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            enter(a, 0)?;
            assert_eq!(a.runtime.resources.current_motion().unwrap().0.index, 28);
        }
        let mut packet = None;
        let mut removed = 0;
        for t in (0..=1500).step_by(10) {
            for a in [&mut p, &mut q] {
                a.update(t, &Default::default(), None)?;
            }
            let mut out = vec![];
            p.objects.publish_creations(1, &mut out)?;
            out.extend(p.objects.take_messages());
            p.objects.publish_removals(&mut out)?;
            for msg in out {
                match msg.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        let create = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        assert!(packet.is_none());
                        assert_eq!(create.index, STAMP);
                        assert_eq!(create.parameter, 240);
                        assert_eq!(create.position, [if right { 470 } else { 330 }, 231, 0]);
                        assert!(q.objects.instances.is_empty());
                        let mut bad = create.clone();
                        bad.parameter += 1;
                        assert!(!q.receive_fighter_stationary(bad, 1)?);
                        assert!(!q.receive_fighter_stationary(create.clone(), 0)?);
                        assert!(q.receive_fighter_stationary(create.clone(), 1)?);
                        assert!(!q.receive_fighter_stationary(create.clone(), 1)?);
                        for a in [&p, &q] {
                            let o = &a.objects.instances[0];
                            assert_eq!(o.animation.as_ref().unwrap().flip_type, Some(3));
                            assert_eq!(o.body_scale(), 240. * 0.004032258_f32);
                            assert!(o.particle.is_none());
                            assert_eq!(a.effects.flashes.len(), 1);
                        }
                        packet = Some(create);
                    }
                    DESTROY_OBJECT => {
                        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                        q.objects.receive_destroy(id)?;
                        removed += 1;
                    }
                    _ => anyhow::bail!("unexpected stamp notification {}", msg.opcode),
                }
            }
            if let Some(req) = p.runtime.pending_request().cloned() {
                q.receive_state(&req)?;
            }
            p.apply_local_notifications()?;
        }
        // 90DB30 的默认值是 −1。4AAB85 在透明末帧没有发 17，场景号仍被占用。
        assert_eq!(removed, 0);
        let packet = packet.context("missing stamp")?;
        assert!(!q.receive_fighter_stationary(packet.clone(), 1)?);
        for a in [&p, &q] {
            assert_eq!(a.objects.instances.len(), 1);
            let obj = &a.objects.instances[0];
            assert_eq!(obj.peer_id, Some(packet.identity));
            assert!(obj.animation.as_ref().unwrap().finished);
            assert!(obj.attack_boxes().is_empty());
        }
        q.objects.receive_destroy(packet.identity)?;
        q.objects.advance(1501, q.runtime.position(), true)?;
        assert!(q.objects.instances.is_empty());
        assert!(!q.receive_fighter_stationary(packet.clone(), 1)?);
        for a in [&mut p, &mut q] {
            assert!(a.charging_strongest());
            assert!(a.effects.flashes.is_empty());
            assert!(
                a.effects
                    .animations
                    .iter()
                    .any(|e| e.attached && e.path.contains("charge"))
            );
            a.leave_room_objects(1501)?;
            a.objects.reset_for_room();
            assert!(a.objects.instances.is_empty());
            assert!(a.take_strongest_speeds().is_empty());
            assert!(!a.charging_strongest());
            assert!(
                !a.effects
                    .animations
                    .iter()
                    .any(|e| e.attached && e.path.contains("strongestlowkick"))
            );
        }
        assert!(!q.receive_fighter_stationary(packet, 1)?);
    }
    Ok(())
}

/// 牵引以 SD 偏移为中心，减速使用角色原点；速度通知保留已在范围内对象的位移时钟。
#[test]
fn fighter_striker_strongest_charge() -> Result<()> {
    let pvf = archive()?;
    let mut p = actor(&pvf, false)?;
    let mut q = actor(&pvf, true)?;
    for a in [&mut p, &mut q] {
        enter(a, 0)?;
        enter(a, 1)?;
    }
    let actor = |id, x, z, team| AuraActor {
        identity: [0x211, id],
        position: [x, 230, z],
        team,
        excluded: false,
    };
    let owner = AuraActor {
        identity: OWNER,
        ..actor(0, 400, 0, 0)
    };
    let points = [
        owner,
        actor(1, 330, 0, 1),
        actor(2, 600, 0, 1),
        actor(3, 465, 0, 0),
        actor(4, 500, 151, 1),
        actor(5, 540, 0, 1),
    ];
    let targets = points.map(|point| PullActor {
        point,
        kind: TargetKind::Normal,
        fixture: point.identity[1] == 5,
    });
    let mut changes = AuraChanges::default();
    let mut rows = vec![];
    assert!(q.needs_pull_targets() && q.has_auras() && q.needs_aura_target_kinds());
    q.advance_skill_auras(0, owner, &points, &mut changes);
    changes.append_to(&mut rows);
    // 4A6CE0 只用 X/Y 计算范围。目标 4 在减速的半径边界，Z=151 只排除牵引。
    rows.sort_by_key(|row| row.0);
    assert_eq!(rows.len(), 2);
    for ((id, change), expected) in rows.into_iter().zip([points[1], points[4]]) {
        assert_eq!(id, expected.identity);
        assert_eq!(
            (change.kind, change.percent, change.value),
            (10, true, -50.)
        );
    }
    let mut moves = vec![];
    q.collect_pulls(0, &targets, &mut moves);
    assert!(moves.is_empty());
    let effect = |speed: u16| SkillEffectPacket {
        identity: OWNER,
        skill: 71,
        data: speed.to_le_bytes(),
    };
    assert!(!p.receive_strongest_speed(effect(150))?);
    assert!(!q.receive_strongest_speed(effect(301))?);
    assert!(q.receive_strongest_speed(effect(150))?);
    q.collect_pulls(100, &targets, &mut moves);
    assert_eq!(
        moves,
        [(points[1].identity, [9, 0]), (points[2].identity, [-9, 0])]
    );
    moves.clear();
    q.collect_pulls(350, &targets[..1], &mut moves);
    assert!(moves.is_empty());
    for t in [0, 500, 1000, 4999, 5000] {
        p.update(t, &Default::default(), None)?;
        assert_eq!(p.runtime.pending_request().is_some(), t == 5000);
    }
    p.apply_local_notifications()?;
    assert!(!p.charging_strongest());
    assert_eq!(p.runtime.resources.current_motion().unwrap().0.index, 30);
    q.update(5000, &Default::default(), None)?;
    assert!(q.runtime.pending_request().is_none());
    enter(&mut q, 2)?;
    assert!(!q.receive_strongest_speed(effect(150))?);
    Ok(())
}

/// 受击停顿只冻结状态计时和主体。换到别的动作或死亡时，旧角色挂层和音组立即退出。
#[test]
fn fighter_striker_strongest_interrupted() -> Result<()> {
    use crate::character::runtime_resources::ActionOutput;
    let pvf = archive()?;
    for remote in [false, true] {
        for dead in [false, true] {
            let mut p = actor(&pvf, remote)?;
            enter(&mut p, 0)?;
            enter(&mut p, 1)?;
            for now in (0..=1000).step_by(10) {
                p.update(now, &Default::default(), None)?;
            }
            let loops = p.runtime.resources.drain_outputs();
            assert_eq!(loops.iter().filter(|o| matches!(o, ActionOutput::StatusLoop(tag, 26) if tag=="R_STRONG_LOWKICK_LOOP")).count(), 1);
            let before = ChargeTime::elapsed(&p.runtime.resources);
            p.runtime.pause_for_hit(100)?;
            p.update(1050, &Default::default(), None)?;
            assert_eq!(ChargeTime::elapsed(&p.runtime.resources), before);
            assert!(p.runtime.resources.current_motion().unwrap().1.IsPause());
            assert!(p.charging_strongest());
            if dead {
                p.runtime.hp.dead = true;
                p.runtime.hp.value = 0;
            }
            p.receive_state(&StateRequest {
                state: if dead {
                    CharacterState::Dead
                } else {
                    CharacterState::Standing
                },
                arguments: if dead { vec![0] } else { vec![] },
                priority: 3,
                sent: true,
            })?;
            p.update(1101, &Default::default(), None)?;
            assert!(!p.charging_strongest());
            assert!(p.profession.fighter().unwrap().strongest.charge.is_none());
            assert!(p.profession.fighter().unwrap().strongest.stage.is_none());
            assert!(
                !p.effects
                    .animations
                    .iter()
                    .any(|a| a.attached && a.path.contains("strongestlowkick"))
            );
            let stops = p.runtime.resources.drain_outputs();
            assert_eq!(
                stops
                    .iter()
                    .filter(|o| matches!(o, ActionOutput::StopSoundGroup(26)))
                    .count(),
                1
            );
        }
    }
    Ok(())
}

/// 主体 ANI 的真实交集打包成 13h，控制端失误不受伤，成功才播放命中层且全程只推近一次。
#[test]
fn fighter_striker_strongest_impact() -> Result<()> {
    let pvf = archive()?;
    let rules = DamageRules::load(&pvf)?;
    for remote in [false, true] {
        let mut p = actor(&pvf, remote)?;
        let mut target = PlayerCharacter::load_job(&pvf, 1, [470., 230., 0.], 0, 0, 60, 0)?;
        target.runtime.network_identity = Some([0x111, 22]);
        target.update(0, &Default::default(), None)?;
        enter(&mut p, 0)?;
        enter(&mut p, 1)?;
        enter(&mut p, 2)?;
        assert_eq!(p.runtime.resources.motions.attack.damage, 22033.);
        assert!(
            p.runtime
                .resources
                .motions
                .current_attack_boxes()
                .is_empty()
        );
        let hit = p
            .runtime
            .resources
            .current_motion()
            .unwrap()
            .1
            .GetFrameStartTime(3);
        p.update(hit, &Default::default(), None)?;
        let mut packet = kick_contact(&p, &target, true)?;
        let x = f32::from_bits(packet.contact_x_bits);
        let hp = target.runtime.hp.value;
        let miss = receive_initial_character_hit(&packet, &mut p, &mut target, &rules)?;
        assert!(miss.received);
        assert_eq!(target.runtime.hp.value, hp);
        assert!(p.effects.screen_animations.is_empty());
        packet.stuck = false;
        let result = receive_initial_character_hit(
            &HitPacket::decode_body(&packet.encode_body())?,
            &mut p,
            &mut target,
            &rules,
        )?;
        assert!(result.received);
        assert!(target.runtime.hp.value < hp);
        assert_eq!(p.effects.screen_animations.len(), 3);
        assert_eq!(p.effects.screen_animations[2].clock.flip_type, Some(3));
        assert_eq!(p.effects.screen_animations[0].clock.flip_type, None);
        assert_eq!(p.effects.zoom_frame(hit + 100).is_some(), !remote);
        if !remote {
            let zoom = p.effects.zoom_frame(hit + 100).unwrap();
            assert_eq!(zoom.scale, 1.5);
            assert_eq!(zoom.center, [(400 + x as i32) / 2, 230, 60]);
        }
        p.update(hit + 2000, &Default::default(), None)?;
        assert!(p.effects.screen_animations.is_empty());
        assert!(p.effects.zoom_frame(hit + 2000).is_none());
        let table = Arc::new(
            dnf_pvf::parameter::EtcParameterDocument::parse(&pvf.read("etc/etcparameter.etc")?)?
                .pvp_equalization()?,
        );
        p.install_pvp_skills(&pvf, &table, &[])?;
        let s = &p.runtime.skills.skills[&SKILL];
        assert_eq!(s.level_data(0, 1, None), 5940);
        let equalized = s.fixed_damage(0, Some(&mut p.skill_environment.modifier));
        enter(&mut p, 2)?;
        assert_eq!(p.runtime.resources.motions.attack.damage, equalized as f32);
    }
    Ok(())
}

/// 取终结踢当前帧和受击者当前帧的真实交集，生成两端使用的同一份 13。
fn kick_contact(p: &PlayerCharacter, target: &PlayerCharacter, stuck: bool) -> Result<HitPacket> {
    let boxes = p.runtime.resources.motions.current_attack_boxes();
    let damage = &target
        .runtime
        .resources
        .motions
        .current_frame()
        .unwrap()
        .damage_boxes;
    let contact = crate::collision::intersect_animation_boxes(
        &boxes,
        p.runtime.position(),
        true,
        damage,
        target.runtime.position(),
        false,
    )
    .context("no kick contact")?;
    let [x, y, z] = contact.origin;
    let [w, d, h] = contact.size;
    Ok(HitPacket {
        attacker: OWNER,
        target: [0x111, 22],
        contact_x_bits: x.to_bits(),
        contact_remaining: [y, z, w, d, h].map(|v| v as i16),
        stuck,
        random_seed: 123,
    })
}

/// 从实际快捷栏开始，按顺序传递状态、加速、踏地及命中消息，在命中镜头尚未结束时换房。
#[test]
fn fighter_striker_strongest_pair_room() -> Result<()> {
    use dnf_protocol::peer::ObjectMessage;
    let pvf = archive()?;
    let rules = DamageRules::load(&pvf)?;
    let map = crate::world::CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    let mut p = actor(&pvf, false)?;
    let mut q = actor(&pvf, true)?;
    let shortcut = p.skill_environment.bindings.shortcuts[0];
    let attack = p.skill_environment.bindings.keys[&(LogicalKey::Attack as i32)].key;
    let mut input = BindingInputContext::default();
    let mut stages = vec![];
    let mut speed = None;
    let mut stamp = None;
    let mut uses = 0;
    let mut charge = None;
    for t in (0..=7000).step_by(10) {
        let key = if t == 10 {
            Some(shortcut)
        } else if p.charging_strongest() {
            let age = t - *charge.get_or_insert(t);
            (age < 1000 && age % 100 == 0).then_some(attack)
        } else {
            None
        };
        step(&mut p, &mut input, t, key)?;
        q.update(t, &Default::default(), None)?;
        let mut out = vec![];
        p.apply_notifications(Some(&mut out))?;
        p.objects.publish_creations(1, &mut out)?;
        out.extend(p.objects.take_messages());
        p.objects.publish_removals(&mut out)?;
        for msg in out {
            match msg.opcode {
                CHANGE_SKILL_EFFECT => {
                    let change = SkillEffectPacket::<2>::decode_body(&msg.body)?;
                    assert!(q.receive_strongest_speed(change.clone())?);
                    if u16::from_le_bytes(change.data) > 100 {
                        speed = Some(change);
                    }
                }
                CREATE_PASSIVE_OBJECT => {
                    let create = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    assert_eq!(create.index, STAMP);
                    assert!(q.receive_fighter_stationary(create.clone(), 1)?);
                    assert!(!q.receive_fighter_stationary(create.clone(), 1)?);
                    assert!(stamp.replace(create).is_none());
                }
                _ => {
                    let packet = ObjectMessage::decode(&msg, [0; 2], OWNER, |_| None)?
                        .context("未识别的武神强踢消息")?;
                    match &packet {
                        ObjectMessage::State(s) if s.state == 61 => {
                            stages.push(s.arguments.clone())
                        }
                        ObjectMessage::UseSkill(s) => {
                            assert_eq!(i32::from(s.skill), SKILL);
                            uses += 1;
                        }
                        _ => {}
                    }
                    assert!(q.receive_object(packet, 1, &map, &mut None)?);
                }
            }
        }
        assert_eq!(p.charging_strongest(), q.charging_strongest(), "{t}");
        if !StrongestLowKick::handles(p.runtime.action.state) {
            continue;
        }
        assert_eq!(
            p.runtime.resources.current_motion().unwrap().0.index,
            q.runtime.resources.current_motion().unwrap().0.index,
            "{t}"
        );
        if p.profession.fighter().unwrap().strongest.stage != Some(KickStage::Kick)
            || p.runtime
                .resources
                .motions
                .current_attack_boxes()
                .is_empty()
        {
            continue;
        }
        assert_eq!(stages, [vec![0], vec![1], vec![2]]);
        assert_eq!(uses, 1);
        let prepare = || -> Result<PlayerCharacter> {
            let mut target = PlayerCharacter::load_job(&pvf, 1, [470., 230., 0.], 0, 0, 60, 0)?;
            target.runtime.network_identity = Some([0x111, 22]);
            target.update(0, &Default::default(), None)?;
            Ok(target)
        };
        let mut local = prepare()?;
        let mut remote = prepare()?;
        let body = kick_contact(&p, &local, false)?.encode_body();
        assert_eq!(body, kick_contact(&q, &remote, false)?.encode_body());
        for (a, target, control) in [(&mut p, &mut local, true), (&mut q, &mut remote, false)] {
            let hp = target.runtime.hp.value;
            assert_eq!(a.objects.instances.len(), 1);
            assert!(a.objects.instances[0].attack_boxes().is_empty());
            let hit = HitPacket::decode_body(&body)?;
            assert!(receive_initial_character_hit(&hit, a, target, &rules)?.received);
            assert!(target.runtime.hp.value < hp);
            assert_eq!(a.effects.screen_animations.len(), 3);
            assert_eq!(a.effects.zoom_frame(t + 100).is_some(), control);
            a.leave_room_objects(t + 1)?;
            a.objects.reset_for_room();
            assert!(a.objects.instances.is_empty());
            assert!(a.effects.screen_animations.is_empty());
            assert!(a.effects.zoom_frame(t + 100).is_none());
            assert!(!a.charging_strongest());
        }
        assert_eq!(local.runtime.hp.value, remote.runtime.hp.value);
        assert!(!q.receive_strongest_speed(speed.context("没有收到连按加速")?)?);
        assert!(!q.receive_fighter_stationary(stamp.context("没有收到踏地对象")?, 1)?);
        return Ok(());
    }
    anyhow::bail!("未触发武神强踢终结命中")
}
