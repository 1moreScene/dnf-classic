//! 6B3D80 在落地后按武器生成同队受体的属性，HUD 和属性结算必须同进同退。
use super::*;
use crate::character::equipment_effects::AuraActor;
use crate::passive_object::ObjectDefinition;
use std::sync::Arc;

/// 用一级五列和 24002 原物件检查启用时刻、范围边界、团队选择与收回。
#[test]
fn status_audit_priest_driver() -> Result<()> {
    let (pvf, _, mut battle, _) = fixture()?;
    let pos = [300, 300, 0];
    let mut priest = PlayerCharacter::load_job(&pvf, 4, pos.map(|p| p as f32), 0, 0, 60, 2)?;
    priest.runtime.network_identity = Some([0x111, 11]);
    priest.install_skills(&pvf, &[[13, 1]])?;
    let mut friend = actor(&pvf, 22, pos)?;
    let mut enemy = actor(&pvf, 33, pos)?;
    let mut actors = [11, 22, 33].map(|id| AuraActor {
        identity: [0x111, id],
        position: pos,
        team: u16::from(id == 33),
        excluded: false,
    });
    let def = Arc::new(ObjectDefinition::load(&pvf, 24002)?);
    for (weapon, (kind, value)) in [(15, 5.), (0, 25.), (10, 30.), (11, 30.), (33, -3.)]
        .into_iter()
        .enumerate()
    {
        let skill = &priest.runtime.skills.skills[&13];
        let raw = skill.level_data(weapon as i32, skill.level, None) as u16;
        let [lo, hi] = raw.to_le_bytes();
        let [a, b] = (skill.static_data(4, None) as u16).to_le_bytes();
        let now = weapon as i32 * 2000;
        let id = priest.objects.create_at_level(
            def.clone(),
            pos.map(|p| p as f32),
            true,
            now,
            skill.static_data(3, None),
        )?;
        let slot = priest
            .objects
            .instances
            .iter()
            .position(|o| o.id == id)
            .unwrap();
        priest.objects.instances[slot].install_driver([0, weapon as u8, lo, hi, a, b])?;
        for (delta, phase, dx, count) in [
            (0, 2, 400, 0),
            (1, 3, 400, 2),
            (250, 3, 401, 2),
            (251, 3, 401, 1),
            (501, 3, 400, 2),
            (502, 4, 400, 0),
        ] {
            let time = now + delta;
            actors[1].position[0] = pos[0] + dx;
            if delta == 1 || phase == 4 {
                priest.objects.instances[slot].receive_action_state(phase, time)?;
            }
            let changes = battle.object_aura_changes(
                time,
                &actors,
                [&mut priest, &mut friend, &mut enemy].into_iter(),
            );
            assert_eq!(changes.len(), count, "weapon={weapon}, delta={delta}");
            for (i, actor) in actors.iter().enumerate() {
                let display = battle
                    .aura_status_changes(Some(actor.identity), time)
                    .map(|(c, t)| (c.kind, c.value, c.percent, t))
                    .collect::<Vec<_>>();
                let applied = changes
                    .iter()
                    .filter(|(id, _)| *id == actor.identity)
                    .map(|(_, c)| (c.kind, c.value, c.percent, 0))
                    .collect::<Vec<_>>();
                assert_eq!(display, applied);
                assert_eq!(
                    display,
                    vec![(kind, value, false, 0); usize::from(i < count)]
                );
            }
            assert_eq!(battle.aura_status_changes(None, time).count(), 0);
        }
    }
    Ok(())
}

/// 与战斗循环共用设备沿、状态通知、脚本冷却与物件更新，避免直接伪造离手位。
fn monk_step(
    player: &mut PlayerCharacter,
    keys: &mut crate::input::BindingInputContext,
    now: i32,
    driver: bool,
    punch: bool,
) -> Result<()> {
    let bindings = &mut player.skill_environment.bindings;
    keys.primary.set_key(bindings.shortcuts[0], driver);
    keys.primary.set_key(
        bindings.keys[&(crate::character::input::LogicalKey::Attack as i32)].key,
        punch,
    );
    let held = bindings.sample(keys, &mut player.runtime, true);
    player.update(now, &held, None)?;
    player.apply_local_notifications()
}

/// 从同版装备表中每类挑一件有耐久的圣职者武器，另测空槽走默认件 35000。
#[test]
fn monk_driver_weapons() -> Result<()> {
    use crate::character::{StateRequest, action_entry::ActionMotion, equipment::EquipmentRules};
    use dnf_protocol::player::EquippedItem;
    use dnf_pvf::{character::Document, equipment::Catalog};
    let (pvf, _, mut battle, _) = fixture()?;
    let rules = EquipmentRules::load(&pvf)?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let (_, doc) = Document::for_job(&pvf, 4)?;
    let mut equipment = std::collections::BTreeMap::new();
    for (&id, equ) in &catalog.0 {
        if equ.slot == 9 && equ.allows_job(4) && !equ.usable(0) {
            let kind = equ.parameters.as_ref().and_then(|p| p.sub_type).unwrap();
            equipment.entry(kind).or_insert(id);
        }
    }
    assert_eq!(equipment.len(), 5);
    let empty = rules.collect(&pvf, &catalog, 4, &[])?;
    assert_eq!((empty.weapon_id, empty.weapon_sub_type()), (35000, 0));
    let pos = [300, 300, 0];
    let actors = [11, 22, 33].map(|id| AuraActor {
        identity: [0x111, id],
        position: pos,
        team: u16::from(id == 33),
        excluded: false,
    });
    let mut friend = actor(&pvf, 22, pos)?;
    let mut enemy = actor(&pvf, 33, pos)?;
    for slot in -1..=4 {
        let equipped = equipment.get(&slot).map(|&id| EquippedItem {
            slot: 9,
            id,
            additional: 0,
            attribute: 0,
            durability: 1,
            look: empty.weapon_id,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        });
        let bonus = rules.collect(&pvf, &catalog, 4, equipped.as_slice())?;
        let weapon = bonus.weapon_index()?;
        assert_eq!(weapon, slot.max(0) as usize);
        let owner = actors[0].identity;
        let mut p = PlayerCharacter::load_job(&pvf, 4, pos.map(|v| v as f32), weapon, 0, 60, 2)?;
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = true;
        p.runtime.physics.locally_controlled = true;
        p.objects.install_scene(owner, false, [].into());
        p.install_skills(&pvf, &[[13, 1], [15, 10], [17, 1]])?;
        p.runtime.skill_input.entries[0] = Some(13);
        let mut keys = crate::input::BindingInputContext::default();
        for now in (0..=1200).step_by(10) {
            monk_step(&mut p, &mut keys, now, now == 20, false)?;
        }
        assert!(!p.runtime.resources.motions.isCarryWeapon(), "slot={slot}");
        assert!(p.ai_skill_on(13));
        let skill = &p.runtime.skills.skills[&13];
        let changes = &p.runtime.common_skills.linked_changes[&13];
        assert_eq!(changes.len(), 3);
        for (col, (kind, percent)) in [(10, false), (11, false), (8, true)]
            .into_iter()
            .enumerate()
        {
            let change = &changes[col];
            let expected =
                skill.static_data(col as i32, None) as f32 * if percent { 0.1 } else { 1. };
            assert_eq!(
                (change.kind, change.percent, change.value),
                (kind, percent, expected)
            );
        }
        let mut check = |p: &mut PlayerCharacter, now, kind: Option<usize>| {
            let rows = battle.object_aura_changes(
                now,
                &actors,
                [&mut *p, &mut friend, &mut enemy].into_iter(),
            );
            assert_eq!(
                rows.len(),
                if kind.is_some() { 2 } else { 0 },
                "slot={slot} now={now}"
            );
            for (i, a) in actors.iter().enumerate() {
                let hud = battle
                    .aura_status_changes(Some(a.identity), now)
                    .map(|(c, t)| (c.kind, c.value, c.percent, t))
                    .collect::<Vec<_>>();
                let applied = rows
                    .iter()
                    .filter(|(id, _)| *id == a.identity)
                    .map(|(_, c)| (c.kind, c.value, c.percent, 0))
                    .collect::<Vec<_>>();
                assert_eq!(hud, applied);
                if let Some(k) = kind.filter(|_| i < 2) {
                    let skill = &p.runtime.skills.skills[&13];
                    let value = skill.level_data(k as i32, skill.level, None) as f32
                        * [0.1, 1., 1., 1., -0.1][k];
                    assert_eq!(hud, vec![([15, 0, 10, 11, 33][k], value, false, 0)]);
                } else {
                    assert!(hud.is_empty());
                }
            }
        };
        check(&mut p, 1200, Some(weapon));
        let next = (weapon + 1) % 5;
        p.change_weapon(&pvf, &doc, next)?;
        check(&mut p, 1450, Some(weapon));
        let request = |state, arguments| StateRequest {
            state,
            arguments,
            priority: 0,
            sent: true,
        };
        for (hit, motion) in [41, 41, 42, 43, 44].into_iter().enumerate() {
            p.receive_state(&request(CharacterState::NormalAttack, vec![hit as i32]))?;
            let (body, _) = p.runtime.resources.motions.getCurrentAnimation().unwrap();
            assert_eq!((body.action, body.index), (ActionMotion::Extra, motion));
            assert_eq!(
                p.effects
                    .animations
                    .iter()
                    .filter(|a| a.attached && a.path.contains("battleauramastery"))
                    .count(),
                1
            );
        }
        p.receive_state(&request(CharacterState::Standing, vec![]))?;
        assert!(
            !p.effects
                .animations
                .iter()
                .any(|a| a.attached && a.path.contains("battleauramastery"))
        );
        for now in (12000..=13200).step_by(10) {
            monk_step(&mut p, &mut keys, now, now == 12000, false)?;
        }
        assert_eq!(p.runtime.common_skills.linked_changes[&13].len(), 3);
        check(&mut p, 13200, Some(next));
        for now in (24000..=25200).step_by(10) {
            monk_step(&mut p, &mut keys, now, true, false)?;
        }
        assert!(p.runtime.resources.motions.isCarryWeapon());
        assert!(!p.ai_skill_on(13));
        assert!(!p.runtime.common_skills.linked_changes.contains_key(&13));
        check(&mut p, 25200, None);
        p.receive_state(&request(CharacterState::NormalAttack, vec![0]))?;
        assert_eq!(
            p.runtime.resources.motions.getCurrentAnimation().unwrap().0.action,
            ActionMotion::NormalAttack
        );
    }
    Ok(())
}

/// 原 ↑↓BUFF 与攻击键走同一份逻辑键映射。切换精通等级与场景，检验实际帧窗口、跳拳和退出。
#[test]
fn monk_driver_combo() -> Result<()> {
    use crate::character::{
        StateRequest,
        action_entry::ActionMotion,
        input::LogicalKey,
        motion_player::AttackSelection,
        state::{JumpMode, JumpPhase},
    };
    let (pvf, mut room, _, _) = fixture()?;
    let arena = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&pvf.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for (pvp, combined) in [(false, false), (false, true), (true, true)] {
        let mut p = PlayerCharacter::load_job(&pvf, 4, [300., 300., 0.], 2, 0, 60, 2)?;
        p.runtime.network_identity = Some([0x111, 11]);
        p.runtime.controlling = true;
        p.runtime.physics.locally_controlled = true;
        p.objects.install_scene([0x111, 11], false, [].into());
        p.install_skills(&pvf, &[[13, 1], [15, 10], [17, u8::from(combined)]])?;
        if pvp {
            p.install_pvp_skills(&pvf, &arena, &[])?;
        }
        let mut keys = crate::input::BindingInputContext::default();
        for now in (0..=1200).step_by(10) {
            for (key, at) in [
                (LogicalKey::Up, 20),
                (LogicalKey::Down, 60),
                (LogicalKey::Buff, 100),
            ] {
                keys.primary.set_key(
                    p.skill_environment.bindings.keys[&(key as i32)].key,
                    now == at,
                );
            }
            monk_step(&mut p, &mut keys, now, false, false)?;
        }
        assert!(!p.runtime.resources.motions.isCarryWeapon(), "pvp={pvp}");
        assert!(p.runtime.skills.skills[&13].remaining_cool_time(1200) > 0);
        let object = p
            .objects
            .instances
            .iter()
            .find(|o| o.driver_present())
            .unwrap();
        assert_eq!(object.attack_enabled, !pvp);
        // 仅在原状态 8 开启续段时接受下一拳，第四拳后门槛来自 17 的第一列。
        let mut segments = Vec::new();
        for now in (1210..=4500).step_by(10) {
            monk_step(&mut p, &mut keys, now, false, now % 40 == 10)?;
            if p.runtime.action.state == CharacterState::NormalAttack {
                let segment = p.runtime.action.attack_index as usize;
                if segments.last() != Some(&segment) {
                    let motions = &mut p.runtime.resources.motions;
                    let expected = motions
                        .attack_resource(&pvf, AttackSelection::Extra(34 + segment))?
                        .unwrap()
                        .damage_bonus;
                    assert_eq!(motions.attack.damage_bonus, expected);
                    assert_eq!(
                        motions.getCurrentAnimation().unwrap().0.index,
                        [41, 41, 42, 43, 44][segment]
                    );
                    assert_eq!(segments.len(), segment);
                    segments.push(segment);
                }
            } else if !segments.is_empty() {
                break;
            }
        }
        assert_eq!(segments.len(), 4 + usize::from(combined), "{segments:?}");
        let request = |state, arguments| StateRequest {
            state,
            arguments,
            priority: 0,
            sent: true,
        };
        p.runtime.physics.axes[2].position = 160.;
        for (count, power, frame) in [(1, 200, 0), (2, 0, 2)] {
            p.receive_state(&request(
                CharacterState::Jump,
                JumpPhase::Airborne.arguments(JumpMode::Normal, power),
            ))?;
            assert_eq!(p.runtime.action.jump_attack_limit, 2);
            p.receive_state(&request(CharacterState::JumpAttack, vec![]))?;
            let (body, clock) = p.runtime.resources.motions.getCurrentAnimation().unwrap();
            assert_eq!(p.runtime.action.jump_attack_count, count);
            assert_eq!(
                (body.action, body.index, clock.frame),
                (ActionMotion::Extra, 0, Some(frame))
            );
        }
        // 55073D 跳过 +35C；原地光环随 24002 消失，本人离手和属性仍在。
        let now = p.runtime.resources.now_ms;
        p.leave_room_objects(now)?;
        room.monster_difficulty.tower = false;
        p.place_in_room(&room, now, [300, 300])?;
        assert!(!p.runtime.resources.motions.isCarryWeapon());
        assert_eq!(p.runtime.common_skills.linked_changes[&13].len(), 3);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(!p.objects.instances.iter().any(|o| o.driver_present()));
        p.runtime.skill_input.entries[0] = Some(13);
        for now in (20000..=21200).step_by(10) {
            monk_step(&mut p, &mut keys, now, now == 20010, false)?;
        }
        assert!(p.objects.instances.iter().any(|o| o.driver_present()));
        assert!(!p.runtime.resources.motions.isCarryWeapon());
        p.leave_room_objects(21200)?;
        room.monster_difficulty.tower = true;
        p.place_in_room(&room, 21200, [300, 300])?;
        assert!(p.runtime.resources.motions.isCarryWeapon());
        assert!(!p.runtime.common_skills.linked_changes.contains_key(&13));
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(!p.objects.instances.iter().any(|o| o.driver_present()));
    }
    Ok(())
}

/// 76BCC6 只向已经创建的 24002 交付武器。即使同帧打断也不允许预支物件、冷却或个人属性。
#[test]
fn monk_driver_interrupt() -> Result<()> {
    use crate::character::StateRequest;
    let (pvf, _, _, _) = fixture()?;
    for after_create in [false, true] {
        let mut p = PlayerCharacter::load_job(&pvf, 4, [300., 300., 0.], 1, 0, 60, 2)?;
        p.install_skills(&pvf, &[[13, 1]])?;
        p.runtime.controlling = true;
        p.runtime.physics.locally_controlled = true;
        p.runtime.skill_input.entries[0] = Some(13);
        p.runtime.network_identity = Some([0x111, 11]);
        p.objects.install_scene([0x111, 11], false, [].into());
        let mut keys = crate::input::BindingInputContext::default();
        for now in (0..=1000).step_by(10) {
            monk_step(&mut p, &mut keys, now, now == 20, false)?;
            if now >= 20 && p.objects.instances.iter().any(|o| o.driver_present()) == after_create {
                assert_ne!(p.runtime.action.state, CharacterState::Standing);
                assert!(p.runtime.resources.motions.isCarryWeapon());
                break;
            }
        }
        let enter = |state| StateRequest {
            state,
            arguments: Vec::new(),
            priority: 0,
            sent: true,
        };
        p.receive_state(&enter(CharacterState::Standing))?;
        assert_eq!(!p.runtime.resources.motions.isCarryWeapon(), after_create);
        assert_eq!(
            p.runtime.skills.skills[&13].remaining_cool_time(p.runtime.resources.now_ms) > 0,
            after_create
        );
        p.receive_state(&StateRequest {
            arguments: vec![0],
            ..enter(CharacterState::Dead)
        })?;
        assert!(p.runtime.resources.motions.isCarryWeapon());
        assert!(!p.runtime.common_skills.linked_changes.contains_key(&13));
    }
    Ok(())
}

/// 一次大步跨过创建帧和末帧，确认受控席 15 的归属、武器列、1A 幂等和放置退出顺序。
#[test]
fn monk_driver_peer() -> Result<()> {
    let (pvf, room, _, _) = fixture()?;
    let owner = [0x111, 11];
    let create = |remote: bool| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&pvf, 4, [300., 300., 0.], 4, 0, 60, 2)?;
        p.install_skills(&pvf, &[[13, 1], [15, 3], [17, 1]])?;
        p.runtime.controlling = !remote;
        p.runtime.physics.locally_controlled = !remote;
        p.runtime.skill_input.entries[0] = Some(13);
        p.runtime.network_identity = Some(owner);
        p.objects.install_scene(owner, remote, [].into());
        Ok(p)
    };
    let (mut p, mut q) = (create(false)?, create(true)?);
    let mut input = crate::input::BindingInputContext::default();
    let mut created = Vec::new();
    let mut effects = Vec::new();
    for now in [
        0, 20, 1100, 1200, 1300, 1500, 1900, 12000, 14500, 14535, 14570, 15100, 15600, 26000,
        28000, 29000,
    ] {
        let b = &mut p.skill_environment.bindings;
        input
            .primary
            .set_key(b.shortcuts[0], matches!(now, 20 | 12000 | 26000 | 28000));
        input.primary.set_key(
            b.keys[&(crate::character::input::LogicalKey::Attack as i32)].key,
            now == 1300,
        );
        let held = b.sample(&mut input, &mut p.runtime, true);
        p.update(now, &held, None)?;
        q.update(now, &Default::default(), None)?;
        let mut output = vec![];
        p.apply_notifications(Some(&mut output))?;
        p.objects.publish_creations(1, &mut output)?;
        for msg in output {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let packet = StationaryObjectPacket::<6>::decode_body(&msg.body)?;
                    assert_eq!(packet.owner, Some(owner));
                    assert_eq!(packet.data[1], 4);
                    assert!(!q.receive_skill_object(packet.clone(), 0, now)?);
                    let mut other = packet.clone();
                    other.data[1] = 1;
                    assert!(!q.receive_skill_object(other, 1, now)?);
                    created.push(packet.data[0]);
                    assert!(q.receive_skill_object(packet.clone(), 1, now)?, "now={now}");
                    assert!(!q.receive_skill_object(packet, 1, now)?);
                }
                CHANGE_SKILL_EFFECT => {
                    let packet = SkillEffectPacket::<1>::decode_body(&msg.body)?;
                    effects.push(packet.data[0]);
                    assert!(q.receive_skill_effect(packet)?);
                    assert!(!q.receive_skill_effect(packet)?);
                }
                _ => {
                    let packet = ObjectMessage::decode(&msg, [0; 2], owner, |_| None)?
                        .context("缺少动作通知")?;
                    assert!(
                        q.receive_object(packet, 1, &room.collision, &mut None)?,
                        "now={now}"
                    );
                }
            }
        }
        assert_eq!(p.runtime.action.state, q.runtime.action.state);
        assert_eq!(
            !p.runtime.resources.motions.isCarryWeapon(),
            !q.runtime.resources.motions.isCarryWeapon()
        );
        assert_eq!(
            p.runtime.common_skills.linked_changes.get(&13),
            q.runtime.common_skills.linked_changes.get(&13)
        );
        assert_eq!(
            p.objects.object_auras().count(),
            q.objects.object_auras().count()
        );
        if now == 1300 {
            assert_eq!(q.runtime.action.state, CharacterState::NormalAttack);
            assert_eq!(q.runtime.resources.motions.getCurrentAnimation().unwrap().0.index, 41);
            assert_eq!(
                p.runtime.resources.motions.current_attack_boxes(),
                q.runtime.resources.motions.current_attack_boxes()
            );
        }
        if now == 14500 {
            assert_ne!(q.runtime.action.state, CharacterState::Standing);
            assert_eq!(q.objects.object_auras().count(), 0);
        }
    }
    assert_eq!(created, [0, 1]);
    assert_eq!(effects, [0, 1]);
    assert!(q.runtime.resources.motions.isCarryWeapon());
    assert_eq!(q.objects.object_auras().count(), 0);
    Ok(())
}
