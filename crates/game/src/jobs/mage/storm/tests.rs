//! 通过施法状态、对象发布和观察席接收验证冰墙、天雷、极冰盛宴。
use super::*;
use crate::{character::StateRequest, jobs::player::PlayerCharacter};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, WarningChild};

/// 读取本机正式 PVF，使用魔法师的五种武器动作。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )
}
/// 正式收包入口不能跳过准备阶段。
fn state(p: &mut PlayerCharacter, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state: CharacterState::Casting,
        arguments,
        priority: 1,
        sent: true,
    })?;
    Ok(())
}
/// 与 740A6B 的初次状态向量保持相同，不让观察席自行创建物件。
fn cast(
    a: &Archive,
    id: i32,
    weapon: usize,
    remote: bool,
    elapsed: i32,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [400., 230., 0.], weapon, 0, 60, 1)?;
    p.install_skills(a, &[[id as u8, 1]])?;
    p.runtime.network_identity = Some([0x111, 7]);
    p.runtime.controlling = !remote;
    p.runtime.resources.facing = if weapon % 2 == 0 {
        MovementDirection::Left
    } else {
        MovementDirection::Right
    };
    p.objects.install_scene([0x111, 7], remote, [].into());
    let args = match id {
        55 => vec![0, 0, 55, 800, 800, 3, 4, 4, 1000, 1000, -1, 800],
        56 => vec![0, 0, 56, 1000, 800, 2, 4, 4],
        59 => vec![0, 0, 59, 1000, 900, 1, 4, 0, 1000, 1000, -1, 800],
        _ => unreachable!(),
    };
    state(&mut p, args)?;
    state(&mut p, if id == 56 { vec![1] } else { vec![1, elapsed] })?;
    Ok(p)
}
/// 由真实发布入口取报文、验证归属，并拒绝同一报文再次安装。
fn deliver(a: &mut PlayerCharacter, b: &mut PlayerCharacter, now: i32) -> Result<usize> {
    let mut messages = Vec::new();
    a.objects.publish_creations(1, &mut messages)?;
    messages.extend(a.objects.take_messages());
    a.objects.publish_removals(&mut messages)?;
    let mut created = 0;
    for m in messages
        .into_iter()
        .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
    {
        if let Ok(child) = WarningChild::decode(&m.body)
            && matches!(&child,WarningChild::Stationary(p)|WarningChild::Additional(p,_) if p.index==23020)
        {
            assert!(b.receive_source_warning_child(&child, now)?);
            assert!(!b.receive_source_warning_child(&child, now)?);
        } else {
            assert!(
                b.receive_mage_stationary_body(&m.body, 1, now)?,
                "未接收 {:?}",
                m.body
            );
            assert!(!b.receive_mage_stationary_body(&m.body, 1, now)?);
        }
        created += 1;
    }
    Ok(created)
}
/// 五种武器共用 ATK，法阵的满蓄直径与雷击的异常槽均由同一次蓄力决定。
#[test]
fn mage_elementalist_storm_weapons() -> Result<()> {
    let a = archive()?;
    for weapon in 0..5 {
        for (id, index, bonus) in [(55, 48012, 300), (56, 23021, 300), (59, 23027, 130)] {
            let mut p = cast(&a, id, weapon, false, 800)?;
            if id == 55 {
                assert_eq!(p.runtime.cursor_position(), Some([400, 230]));
                state(&mut p, vec![0, 0, 55, -1, 800, 3, 0, 4])?;
                state(&mut p, vec![1])?;
            }
            let o = p
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == index)
                .context("缺少施法对象")?;
            if id != 55 {
                assert_eq!(o.attack.as_ref().context("没有攻击")?.damage_bonus, bonus);
            }
            let (value, data) =
                parameters(&p.runtime, id, 1000, &mut p.skill_environment.modifier)?;
            assert_eq!(value, bonus);
            if id == 55 {
                assert_eq!(&data[..4], &100f32.to_le_bytes());
                assert_eq!(data.len(), 10);
            }
            if id == 56 {
                assert_eq!(o.hp, Some(600));
                assert_eq!(o.ice_wall_area(), Some(([400, 230, 0], 75, 180)));
            }
            if id == 59 {
                assert_eq!(&data[4..6], &540u16.to_le_bytes());
                assert_eq!(&data[6..], &150u16.to_le_bytes());
            }
        }
    }
    Ok(())
}
/// 预警、主体与子对象各用实际 15h 身份，在两席校验参数和后继。
#[test]
fn mage_elementalist_storm_peer() -> Result<()> {
    let a = archive()?;
    for (id, elapsed) in [(56, 0), (59, 800), (55, 0), (55, 800)] {
        let mut p = cast(&a, id, 2, false, elapsed)?;
        let mut q = cast(&a, id, 2, true, elapsed)?;
        if id == 55 {
            for who in [&mut p, &mut q] {
                state(who, vec![0, 0, 55, -1, 800, 3, 0, 4])?;
                state(who, vec![1])?;
            }
        }
        assert!(q.objects.instances.is_empty());
        let mut created = deliver(&mut p, &mut q, 0)?;
        for now in (20..=800).step_by(20) {
            for who in [&mut p, &mut q] {
                who.update(now, &Default::default(), None)?;
            }
            created += deliver(&mut p, &mut q, now)?;
            if id == 55
                && let Some(o) = q
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 23020)
            {
                let atk = o.attack.as_ref().context("没有雷击")?;
                assert_eq!(atk.active_status[0].status == 3, elapsed == 800);
                break;
            }
        }
        assert_eq!(
            created,
            match id {
                56 => 6,
                55 => 2,
                _ => 1,
            },
            "技能 {id}"
        );
        if id == 56 {
            for who in [&p, &q] {
                let n = who
                    .objects
                    .instances
                    .iter()
                    .filter(|o| o.definition.index == 23022)
                    .count();
                assert_eq!(n, 5);
                assert_eq!(
                    who.objects
                        .instances
                        .iter()
                        .filter(|o| o.definition.index == 23022)
                        .map(|o| o.position())
                        .collect::<Vec<_>>(),
                    vec![
                        [400, 267, 0],
                        [528, 236, 0],
                        [275, 239, 0],
                        [465, 198, 0],
                        [335, 198, 0]
                    ]
                );
                let wall = who
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 23021)
                    .unwrap();
                assert!(!wall.damage_boxes().is_empty());
                let mut attack = crate::attack::AttackInfo::default();
                assert_eq!(wall.wall_damage_percent(&attack), 100);
                attack.elemental_properties.insert(0);
                assert_eq!(wall.wall_damage_percent(&attack), 150);
            }
            // 69F7A0 的半径边界、双属性减速与友方豁免都通过正式范围投影复核。
            use crate::character::equipment_effects::{AuraActor, AuraChanges};
            let actors = [
                (75, 180, 1),
                (76, 180, 1),
                (150, 180, 1),
                (151, 180, 1),
                (76, 181, 1),
                (76, 180, 0),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (x, z, team))| AuraActor {
                identity: [9, i as u16],
                position: [400 + x, 230, z],
                team,
                excluded: false,
            })
            .collect::<Vec<_>>();
            let mut changes = AuraChanges::default();
            changes.begin(&actors);
            p.objects.scan_object_auras(800, 0, &actors, &mut changes);
            let mut result = Vec::new();
            changes.append_to(&mut result);
            assert_eq!(result.len(), 4);
            assert!(result.iter().all(|(id, s)| matches!(id[1], 1 | 2)
                && matches!(s.kind, 10 | 11)
                && s.value == -600.));
            // 5FB300 耐久耗尽后只剩五份已无攻击的淡出动作，主图和附图同色。
            let wall = p
                .objects
                .instances
                .iter_mut()
                .find(|o| o.definition.index == 23021)
                .unwrap();
            wall.damage_contact(None, 600, true, [400, 230, 0], false, 800)?;
            assert!(wall.ice_wall_area().is_none());
            for now in [820, 970] {
                p.update(now, &Default::default(), None)?;
            }
            let pieces = p
                .objects
                .instances
                .iter()
                .filter(|o| o.definition.index == 23022)
                .collect::<Vec<_>>();
            assert_eq!(pieces.len(), 5);
            assert!(pieces.iter().all(|o| !o.attack_enabled
                && o.layer_color(false) == o.layer_color(true)
                && o.layer_color(true).is_some_and(|c| c[3] > 0 && c[3] < 255)));
            p.update(1140, &Default::default(), None)?;
            assert!(p.objects.instances.is_empty());
        }
    }
    Ok(())
}

/// 复用真实施法时钟推进重复阶段。开始、持续、切换消失动作和独立冰柱尾帧分别断言。
#[test]
fn mage_elementalist_storm_lifetime() -> Result<()> {
    let a = archive()?;
    for id in [55, 56, 59] {
        let mut p = cast(&a, id, 1, false, 800)?;
        let mut hits = 0;
        let mut last = false;
        let mut pieces = false;
        let mut pillars = false;
        let mut vanish = false;
        for now in (20..=12500).step_by(20) {
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            if id == 55 && matches!(now, 200 | 1400 | 2600 | 3800) {
                state(&mut p, vec![1])?;
            }
            if id == 59 && now == 200 {
                assert_eq!(p.camera_position(), [750, 230, 0]);
            }
            p.advance_particles(&a)?;
            let mut live = false;
            let mut visible = false;
            for o in p.objects.instances.iter().filter(|o| !o.dead) {
                if o.definition.index == 23022 {
                    pieces = true;
                }
                if matches!(o.definition.index, 23020 | 23027) && o.attack_enabled {
                    live = true;
                }
                if o.definition.index == 23027 {
                    visible = true;
                }
            }
            if live && !last {
                hits += 1;
            }
            last = live;
            pillars |= p
                .objects
                .effects
                .iter()
                .any(|e| e.path.is_empty() && e.attached.len() == 9);
            vanish |= visible && p.runtime.casting.is_none();
        }
        assert_eq!(
            hits,
            match id {
                55 => 4,
                59 => 8,
                _ => 0,
            },
            "技能 {id}"
        );
        if id == 56 {
            assert!(pieces);
        }
        if id == 59 {
            assert!(pillars && vanish);
        }
        assert!(p.objects.instances.is_empty(), "技能 {id}");
        assert!(p.objects.effects.is_empty());
        assert!(p.runtime.cursor_effects().next().is_none());
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}
/// 882090 按法师本人限距，角色受击中断立即失去光标，消失动作仍由独立时钟走完。
#[test]
fn mage_elementalist_storm_cursor_interrupt() -> Result<()> {
    let a = archive()?;
    let mut p = cast(&a, 55, 0, false, 0)?;
    assert_eq!(p.camera_position(), [400, 230, 0]);
    p.runtime.resources.input_directions = [MovementDirection::Right, MovementDirection::Stopped];
    p.runtime.advance_target_cursor(0)?;
    for _ in 0..120 {
        p.runtime.advance_target_cursor(10)?;
    }
    assert_eq!(p.camera_position(), [900, 230, 0]);
    p.receive_state(&StateRequest {
        state: CharacterState::Standing,
        arguments: Vec::new(),
        priority: 1,
        sent: true,
    })?;
    assert!(p.runtime.cursor_position().is_none());
    p.update(1, &Default::default(), None)?;
    assert!(p.runtime.cursor_effects().next().is_some());
    p.update(750, &Default::default(), None)?;
    assert!(p.runtime.cursor_effects().next().is_none());
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 698790 的空帧必须单独计时，九层中同号的先后次序可复核。698AD0 的尾音只按动画年龄触发一次。
#[test]
fn mage_elementalist_storm_pillar_clock() -> Result<()> {
    let a = archive()?;
    let mut world = cast(&a, 59, 1, false, 800)?.objects;
    let actor = [400, 230, 0];
    let mut start = 0;
    for now in (20..=700).step_by(20) {
        world.advance(now, actor, true)?;
        if !world.effects.is_empty() {
            start = now;
            break;
        }
    }
    assert_eq!(world.effects.len(), 1);
    world.end_ice_field(start)?;
    let effect = &mut world.effects[0];
    assert!(effect.path.is_empty() && effect.independent);
    assert_eq!(effect.animation.clip.frames.len(), 1);
    assert!(effect.animation.clip.frames[0].attack_boxes.is_empty());
    let duration = effect
        .attached
        .iter()
        .map(|a| a.clock.clip.duration_ms())
        .max()
        .unwrap();
    assert_eq!(effect.animation.clip.duration_ms(), duration);
    assert_eq!(
        effect.attached.iter().map(|a| a.layer).collect::<Vec<_>>(),
        vec![0, 0, 1, 1, 2, 2, 3, 3, 4]
    );
    let names = effect
        .attached
        .iter()
        .map(|a| a.path.to_ascii_lowercase())
        .collect::<Vec<_>>();
    for (path, kind) in names.iter().zip([
        "normal",
        "disappear1",
        "dodge",
        "disappear2",
        "dust1",
        "disappear3",
        "dust2",
        "disappear4",
        "lighting",
    ]) {
        assert!(path.contains(kind), "{path} {kind}");
    }
    effect.animation.set_paused(true, start)?;
    for layer in &mut effect.attached {
        layer.clock.set_paused(true, start)?;
    }
    world.advance(start + 100, actor, true)?;
    let effect = &mut world.effects[0];
    effect.animation.set_paused(false, start + 100)?;
    for layer in &mut effect.attached {
        layer.clock.set_paused(false, start + 100)?;
    }
    let mut sounds = Vec::new();
    for elapsed in [1299, 1300, 1301, duration - 1, duration] {
        world.advance(start + 100 + elapsed, actor, true)?;
        sounds.extend(
            world
                .outputs
                .drain(..)
                .filter_map(|(_, _, _, cmd)| match cmd {
                    crate::action::Command::Sound(name) if name.starts_with("ARCTICF_ICE_") => {
                        Some(name)
                    }
                    _ => None,
                }),
        );
        assert_eq!(sounds.len(), if elapsed < 1300 { 1 } else { 2 });
        assert_eq!(world.effects.is_empty(), elapsed >= duration);
    }
    assert_eq!(sounds, ["ARCTICF_ICE_IN", "ARCTICF_ICE_OUT"]);
    assert!(world.instances.is_empty());
    Ok(())
}
