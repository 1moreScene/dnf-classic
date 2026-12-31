//! 本地 Citris-60 实表、场景双身份和状态 05、名单 1A 的交叉验证。
use super::*;
use crate::{
    action::{Candidate, Key, Kind},
    character::{StateRequest, equipment_effects::StatusProjection},
};
use dnf_protocol::peer::SkillTargetPacket;
use dnf_pvf::character::Document;
use std::sync::Arc;

const CASTER: [u16; 2] = [0x111, 2];
const MEMBER: [u16; 2] = [0x111, 3];

/// 所有技能行、施放时间和武器表从原始脚本建立。
fn archive() -> Result<Archive> {
    crate::test_archive()
}

/// 每个端持有自己的施法者副本和状态时钟。
fn source(a: &Archive, weapon: usize, local: bool, skills: &[[u8; 2]]) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [0.; 3], weapon, 0, 60, 1)?;
    p.install_skills(a, skills)?;
    p.runtime.network_identity = Some(CASTER);
    p.runtime.controlling = local;
    p.skill_environment.controlling = local;
    p.skill_environment.network_identity = Some(CASTER);
    p.runtime
        .set_party_targets([(CASTER, [0; 3]), (MEMBER, [10, 0, 0])]);
    scene(&mut p, 10);
    Ok(p)
}

/// 另一职业的受体无需本地拥有施法者的技能。
fn member(a: &Archive) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 0, [10., 0., 0.], 1, 0, 60, 0)?;
    p.runtime.network_identity = Some(MEMBER);
    Ok(p)
}

/// 同一场景含存活队友、敌对玩家、死亡队友和同队 APC。
fn scene(p: &mut PlayerCharacter, x: i32) {
    let person = |id, team, alive, x, kind| Candidate {
        key: Key::Character(id),
        network: Some(id),
        team: Some(team),
        level: 60,
        alive,
        position: [x, 0, 0],
        kind,
        right: true,
        hp: Some(i32::from(alive)),
        max: Some(1),
        mp: None,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    p.objects.install_scene(
        CASTER,
        !p.runtime.controlling,
        Arc::from([
            person(CASTER, 0, !p.runtime.hp.dead, 0, Kind::Character(4)),
            person(MEMBER, 0, true, x, Kind::Character(0)),
            person([0x111, 4], 1, true, 1, Kind::Character(4)),
            person([0x111, 5], 0, false, 1, Kind::Character(4)),
            person([0x112, 6], 0, true, 1, Kind::Apc),
        ]),
    );
}

/// 同时覆盖控制端与远端的实际动作接收入口。
fn state(p: &mut PlayerCharacter, state: CharacterState, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    })
}

/// 从当前有效 SKL 构造 76704A 的投掷动作，检查公共施法选择阶段。
fn prepare(p: &mut PlayerCharacter, id: i32) -> Result<()> {
    let s = &p.runtime.skills.skills[&id];
    let m = &mut p.skill_environment.modifier;
    let group = matches!(id, 24 | 45);
    let mut args = Casting::arguments(
        id,
        s.casting_time(m),
        s.static_data(i32::from(id != 24), Some(m)),
        if group { 3 } else { 2 },
    )
    .to_vec();
    if !group {
        args.extend([1000, 1000, s.static_data(0, Some(m)) / 2]);
    }
    state(p, CharacterState::Casting, args)
}

/// 五种武器同一组裸属性下比较个人祝福，换装后不追溯修改已发放的能力行。
#[test]
fn personal_weapon_selection() -> Result<()> {
    let a = archive()?;
    let (_, chr) = Document::for_job(&a, 4)?;
    let mut expected = None;
    let mut p = source(&a, 0, true, &[[19, 5], [20, 1], [21, 1], [22, 1], [23, 1]])?;
    let mut other = member(&a)?;
    let mut projection = StatusProjection::default();
    let original = other.runtime.attributes.integer("[hp max]")?;
    for weapon in 0..5 {
        p.change_weapon(&a, &chr, weapon)?;
        for (id, category) in [(19, 0x25), (20, 0x26), (21, 0x27), (22, 0x48), (23, 0x2d)] {
            prepare(&mut p, id)?;
            state(&mut p, CharacterState::Casting, vec![2])?;
            let cast = p.runtime.personal_cast().context("missing targets")?;
            assert_eq!(cast.skill, id);
            assert!(cast.targets.iter().flatten().any(|v| v.0 == MEMBER));
            state(&mut p, CharacterState::Casting, vec![1, MEMBER[1].into()])?;
            assert!(!p.runtime.common_skills.has_buff_category(category));
            deliver(&mut [&mut p, &mut other])?;
            assert!(other.runtime.common_skills.has_buff_category(category));
            if id == 19 {
                let (_, values, reference) = other.runtime.common_skills.maximum_bonus().unwrap();
                let bonus = (values, reference);
                assert_eq!(*expected.get_or_insert(bonus), bonus);
                assert!(bonus.0[0] > 0 && bonus.0[1] > 0);
                projection.sync_character(&mut other, vec![])?;
                assert_eq!(
                    other.runtime.attributes.integer("[hp max]")?,
                    original + bonus.0[0]
                );
                assert!(!projection.sync_character(&mut other, vec![])?);
            }
            state(&mut p, CharacterState::Standing, vec![])?;
        }
        assert!(other.runtime.fountain_aura().is_some());
    }
    prepare(&mut p, 19)?;
    state(&mut p, CharacterState::Casting, vec![2])?;
    let range = p.runtime.personal_cast().unwrap().range;
    p.runtime.set_party_targets([(MEMBER, [range, 0, 0])]);
    assert!(state(&mut p, CharacterState::Casting, vec![1, MEMBER[1].into()]).is_err());
    Ok(())
}

/// 24、45 只由控制端取一次快照。远端移动、重复包、跨队和离场不改变已发名单。
#[test]
fn group_delivery_two_views() -> Result<()> {
    let a = archive()?;
    for weapon in 0..5 {
        let skills = [[19, 5], [24, 1], [45, 1]];
        let mut p = source(&a, weapon, true, &skills)?;
        let mut copy = source(&a, weapon, false, &skills)?;
        let mut other = member(&a)?;
        let mut view = member(&a)?;
        scene(&mut copy, i32::from(i16::MAX));
        for (id, category) in [(24, 0x25), (45, 0x2e)] {
            for actor in [&mut p, &mut copy] {
                prepare(actor, id)?;
                state(actor, CharacterState::Casting, vec![1])?;
            }
            let packets = p.take_blessing_packets();
            assert_eq!(packets.len(), 1);
            let body = &packets[0].body;
            let list = SkillTargetPacket::decode_body(body)?;
            assert_eq!(list.targets.len(), 3);
            assert!(
                [CASTER, MEMBER, [0x112, 6]]
                    .iter()
                    .all(|id| list.targets.contains(id))
            );
            assert!(!copy.runtime.common_skills.has_buff_category(category));
            for bad in [MEMBER, [0x111, 4]] {
                let mut packet = SkillTargetPacket::decode_body(body)?;
                packet.targets.push(bad);
                assert!(!copy.receive_priest_blessing(&packet.message()?.body)?);
            }
            assert!(copy.receive_priest_blessing(body)?);
            assert!(!copy.receive_priest_blessing(body)?);
            assert!(copy.take_blessing_packets().is_empty());
            deliver(&mut [&mut p, &mut other])?;
            deliver(&mut [&mut copy, &mut view])?;
            for target in [&p, &copy, &other, &view] {
                let c = &target.runtime.common_skills;
                assert!(c.has_buff_category(category));
                let bonus = |s: &crate::jobs::common::CommonSkills| {
                    s.maximum_bonus()
                        .map(|(_, values, reference)| (values, reference))
                };
                assert_eq!(bonus(c), bonus(&p.runtime.common_skills));
                if id == 45 {
                    assert_eq!(c.changes().count(), 2);
                }
            }
            for actor in [&mut p, &mut copy] {
                state(actor, CharacterState::Standing, vec![])?;
            }
        }
    }
    Ok(())
}

/// 两份受体名单允许成员进出，阶段 2 不携带名单，重复和损坏的包不再扣次数。
#[test]
fn distinct_wind_phases() -> Result<()> {
    let a = archive()?;
    let mut p = source(&a, 2, true, &[[26, 1]])?;
    let mut copy = source(&a, 2, false, &[[26, 1]])?;
    let mut other = member(&a)?;
    let wind = CharacterState::for_job(PriestState::HealWind);
    for actor in [&mut p, &mut copy] {
        state(actor, wind, vec![0])?;
        assert!(!actor.usage.use_counts.contains_key(&26));
        state(actor, wind, vec![1])?;
    }
    assert_eq!(p.usage.use_counts[&26], 1);
    assert_eq!(p.runtime.damage.delayed.len(), 1);
    assert!(p.runtime.damage.delayed[0].hp);
    deliver(&mut [&mut p, &mut other])?;
    assert_eq!(other.runtime.damage.delayed.len(), 2);
    for phase in 0..=2 {
        if phase == 1 {
            scene(&mut p, i32::from(i16::MAX));
            let radius = p.runtime.skills.skills[&26].static_data(1, None) / 2;
            p.send_blessing_list(26, 1, radius)?;
        } else if phase == 2 {
            p.send_blessing_list(26, 2, 0)?;
        }
        let packets = p.take_blessing_packets();
        assert_eq!(packets.len(), 1);
        let body = &packets[0].body;
        let (list, received) = SkillTargetPacket::decode_heal_wind(body)?;
        assert_eq!(phase, received);
        assert_eq!(list.targets.contains(&MEMBER), phase == 0);
        assert!(SkillTargetPacket::decode_heal_wind(&body[..body.len() - 1]).is_err());
        assert!(copy.receive_priest_blessing(body)?);
        assert!(!copy.receive_priest_blessing(body)?);
        if phase == 1 {
            deliver(&mut [&mut p, &mut other])?;
            assert!(p.runtime.common_skills.has_buff_category(0x48));
            assert!(!other.runtime.common_skills.has_buff_category(0x48));
        }
    }
    assert_eq!(copy.runtime.damage.delayed.len(), 1);
    assert!(copy.take_blessing_packets().is_empty());
    Ok(())
}

/// 25 从真正的死亡入口触发，同房间重复死亡不重复创建恢复与 PTL。
#[test]
fn death_and_passives() -> Result<()> {
    let a = archive()?;
    let mut p = source(&a, 3, true, &[[25, 1], [54, 1], [97, 2], [98, 3]])?;
    let mut other = member(&a)?;
    assert_eq!(p.runtime.common_skills.changes().count(), 4);
    let s = &p.runtime.skills.skills[&54];
    assert_eq!(
        p.runtime.common_skills.skill_resistances.len(),
        s.static_data(1, None) as usize
    );
    let amount = s.static_data(0, None);
    let base = p.runtime.attributes.get("[slow resistance]")?;
    let confuse = p.runtime.attributes.integer("[confuse resistance]")?;
    let hold = p.runtime.attributes.integer("[hold resistance]")?;
    let mut projection = StatusProjection::default();
    for first in [true, false] {
        let changes = p.runtime.common_skills.changes().cloned().collect();
        assert_eq!(projection.sync_character(&mut p, changes)?, first);
        let slow = p.runtime.attributes.get("[slow resistance]")?;
        assert_eq!(slow.base, base.base + amount);
        assert_eq!(
            slow.multiplier.to_bits(),
            base.multiplier.to_bits().wrapping_add_signed(amount)
        );
        assert_eq!(
            p.runtime.attributes.integer("[confuse resistance]")?,
            confuse
        );
        assert_eq!(
            p.runtime.attributes.integer("[hold resistance]")?,
            hold + amount
        );
    }
    state(&mut p, CharacterState::Dead, vec![0])?;
    let packets = p.take_blessing_packets();
    assert_eq!(packets.len(), 1);
    assert!(
        !SkillTargetPacket::decode_body(&packets[0].body)?
            .targets
            .contains(&CASTER)
    );
    assert!(p.runtime.damage.delayed.is_empty());
    deliver(&mut [&mut p, &mut other])?;
    assert_eq!(other.runtime.damage.delayed.len(), 2);
    p.sacrifice_soul()?;
    assert!(p.take_blessing_packets().is_empty());
    Ok(())
}

/// 技能快捷栏由绑定采样，经本机 05 与 1A 收发入口推进；手动指定材料库存只用于回放。
fn sample(
    p: &mut PlayerCharacter,
    input: &mut crate::input::BindingInputContext,
    now: i32,
    down: bool,
    out: &mut Vec<dnf_protocol::nudp::PeerMessage>,
) -> Result<()> {
    let bindings = &mut p.skill_environment.bindings;
    input.primary.set_key(bindings.shortcuts[0], down);
    let held = bindings.sample(input, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_notifications(Some(out))?;
    Ok(())
}

/// 7670EE 只在 19 成功后检查被动，封印、缺少材料及带有材料时应分别进入个人或群体动作。
#[test]
fn shortcut_and_material_branch() -> Result<()> {
    let a = archive()?;
    for (sealed, stock, expected) in [(true, true, 19), (false, false, 19), (false, true, 24)] {
        let mut p = source(&a, 1, true, &[[19, 5], [24, 1]])?;
        p.runtime.skills.skills.get_mut(&24).unwrap().sealed = sealed;
        p.runtime.skill_input.entries[0] = Some(19);
        if stock {
            let item = p.runtime.skills.skills[&24].data.consume_items[0].item;
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 73,
                    id: item.try_into()?,
                    additional: 20,
                    ..Default::default()
                });
        }
        p.update(0, &Default::default(), None)?;
        let before = p.usage.mp.value;
        let cost = if expected == 19 {
            vec![19]
        } else {
            vec![19, 24]
        }
        .into_iter()
        .map(|id| p.runtime.skills.skills[&id].mp_cost(-1, Some(&mut p.skill_environment.owner())))
        .collect::<Result<Vec<i32>>>()?
        .into_iter()
        .sum::<i32>();
        let mut input = Default::default();
        let mut out = vec![];
        sample(&mut p, &mut input, 1, true, &mut out)?;
        assert_eq!(
            p.runtime.casting.context("19 did not enter casting")?.skill,
            expected
        );
        assert_eq!(p.usage.mp.value, before - cost);
        assert_eq!(
            p.skill_environment.inventory.take_request().is_some(),
            expected == 24
        );
        for t in (11..2000).step_by(10) {
            sample(&mut p, &mut input, t, false, &mut out)?;
            if p.runtime.personal_cast().is_some()
                || p.runtime.common_skills.has_buff_category(0x25)
            {
                break;
            }
        }
        if expected == 24 {
            assert!(p.runtime.common_skills.has_buff_category(0x25));
            let states = out.iter().filter(|v| v.opcode == 5).count();
            assert!(states >= 2);
            assert_eq!(
                out.iter()
                    .filter(|v| v.opcode == 0x1a && v.body.get(4) == Some(&24))
                    .count(),
                1
            );
        } else {
            assert_eq!(
                p.runtime.personal_cast().context("missing choice")?.skill,
                19
            );
        }
    }
    Ok(())
}

/// 武器切换、插地、空槽和竞技场在同一份角色中重读表；祝福快照只受出手时的有效能力影响。
#[test]
fn blessing_weapons_and_armor() -> Result<()> {
    use crate::character::equipment::EquipmentRules;
    use crate::skill::{SkillDataSource, SkillModification};
    use dnf_protocol::player::EquippedItem;
    use dnf_pvf::{equipment::Catalog, parameter::EtcParameterDocument};
    let a = archive()?;
    let (_, doc) = Document::for_job(&a, 4)?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let default = rules.collect(&a, &catalog, 4, &[])?;
    let mut p = source(
        &a,
        default.weapon_index()?,
        true,
        &[
            [19, 5],
            [20, 1],
            [21, 1],
            [22, 1],
            [23, 1],
            [24, 1],
            [25, 1],
            [26, 1],
            [34, 1],
            [45, 1],
            [51, 1],
            [55, 1],
            [54, 1],
            [97, 1],
            [98, 1],
        ],
    )?;
    let mut other = member(&a)?;
    let table = Arc::new(
        EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?.pvp_equalization()?,
    );
    let mut weapons = std::collections::BTreeMap::new();
    let mut plate = None;
    for (&id, e) in &catalog.0 {
        if !e.allows_job(4) || e.usable(0) {
            continue;
        }
        let Some(kind) = e.parameters.as_ref().and_then(|v| v.sub_type) else {
            continue;
        };
        let item = EquippedItem {
            slot: e.slot,
            id,
            additional: 0,
            attribute: 0,
            durability: 1,
            look: default.weapon_id,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        if e.slot == 9 {
            weapons.entry(kind).or_insert(item);
        } else if e.slot == 11 && kind == 4 {
            plate = Some(item);
        }
    }
    assert_eq!(weapons.len(), 5);
    let mut bonus = rules.collect(&a, &catalog, 4, &[plate.context("no plate")?])?;
    let mut plain = p.runtime.attributes.clone();
    bonus.apply(&mut plain)?;
    bonus.refresh_mastery(&mut p)?;
    let mut mastered = p.runtime.attributes.clone();
    bonus.apply(&mut mastered)?;
    for tag in [
        "[hp max]",
        "[mp max]",
        "[physical defense]",
        "[magical attack]",
        "[magical defense]",
    ] {
        assert!(mastered.integer(tag)? > plain.integer(tag)?, "{tag}");
    }
    for pvp in [false, true] {
        if pvp {
            p.install_pvp_skills(&a, &table, &[])?;
        }
        let mut baseline = None;
        for item in weapons.values().map(std::slice::from_ref).chain([&[][..]]) {
            let bonus = rules.collect(&a, &catalog, 4, item)?;
            p.change_weapon(&a, &doc, bonus.weapon_index()?)?;
            for detached in [false, true] {
                p.runtime.resources.motions.setCarryWeapon(!detached);
                let mut costs = vec![];
                for id in [19, 20, 21, 22, 23, 24, 26, 45, 51, 55] {
                    let s = &p.runtime.skills.skills[&id];
                    let env = &mut p.skill_environment;
                    costs.push((
                        s.mp_cost(-1, Some(&mut env.owner()))?,
                        s.cool_time(-1, Some(&mut env.owner()))?,
                        s.casting_time(&mut env.modifier),
                    ));
                }
                assert_eq!(*baseline.get_or_insert_with(|| costs.clone()), costs);
            }
        }
    }
    let s = &p.runtime.skills.skills[&19];
    let value = s.level_data(0, s.level, None);
    let mut second = source(&a, 2, true, &[[19, 5]])?;
    second
        .runtime
        .attributes
        .set_base("[physical defense]", 0)?;
    second.skill_environment.modifier.slots[9]
        .equipment
        .push(SkillModification {
            job: 4,
            skill: 19,
            index: 0,
            operation: 0,
            amount: 7,
            source: SkillDataSource::LevelInfo,
            mode: 3,
        });
    second.give_blessing(19, 0, Some(MEMBER))?;
    second.skill_environment.modifier.slots[9].equipment.clear();
    second
        .runtime
        .attributes
        .set_base("[physical defense]", 500)?;
    deliver(&mut [&mut second, &mut other])?;
    let dungeon = &second.runtime.skills.skills[&19];
    assert_eq!(
        other.runtime.common_skills.maximum_bonus().unwrap().1[0],
        dungeon.level_data(0, dungeon.level, None) + 7
    );
    assert!(value > 0);
    second.clear_object_effects()?;
    p.clear_object_effects()?;
    assert!(!p.runtime.common_skills.skill_resistances.is_empty());
    assert_eq!(p.runtime.common_skills.changes().count(), 4);
    Ok(())
}

/// 5DE950 由受体携带的光环，两个施法者重叠后按整组取值，离圈或来源离场后只剩另一组。
#[test]
fn fountain_group_ownership() -> Result<()> {
    let a = archive()?;
    let mut caster = source(&a, 4, true, &[[21, 1]])?;
    let mut carrier = member(&a)?;
    caster.give_blessing(21, 0, Some(MEMBER))?;
    deliver(&mut [&mut caster, &mut carrier])?;
    assert!(caster.runtime.fountain_aura().is_none());
    let radius = carrier.runtime.fountain_aura().unwrap().0;
    let mut second = source(&a, 1, true, &[[21, 5]])?;
    second.give_blessing(21, 0, None)?;
    let mut field = AuraChanges::default();
    let third = [0x111, 4];
    let opponent = [0x111, 5];
    let actor = |identity, x, team| AuraActor {
        identity,
        position: [x, 0, 0],
        team,
        excluded: false,
    };
    let mut frame = |now, x, both| {
        let actors = [
            actor(MEMBER, 0, 0),
            actor(CASTER, 0, 0),
            actor(third, x, 0),
            actor(opponent, 0, 1),
        ];
        field.begin(&actors);
        fountain(&mut carrier.runtime, now, actors[0], &actors, &mut field);
        if both {
            fountain(&mut second.runtime, now, actors[1], &actors, &mut field);
        }
        let mut result = vec![];
        field.append_to(&mut result);
        assert!(!result.iter().any(|(id, _)| *id == opponent));
        assert_eq!(result.iter().filter(|(id, _)| *id == MEMBER).count(), 3);
        result
            .into_iter()
            .filter_map(|(id, c)| (id == third).then_some(c.kind))
            .collect::<Vec<_>>()
    };
    assert_eq!(frame(0, 0, true), [10, 11, 34]);
    assert_eq!(frame(249, radius + 10, true), [10, 11, 34]);
    assert!(frame(250, radius + 10, false).is_empty());
    assert_eq!(frame(500, 0, false), [10, 11, 34]);
    Ok(())
}

/// 经绑定快捷键进入圣愈之风，释放前中断不倒扣次数，守护开始后跳跃和超时都生成终止字节。
#[test]
fn wind_input_and_lifecycle() -> Result<()> {
    let a = archive()?;
    for cancel in [None, Some(false), Some(true)] {
        let mut p = source(&a, 3, true, &[[26, 1]])?;
        p.runtime.skill_input.entries[0] = Some(26);
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 73,
                id: 3037,
                additional: 20,
                ..Default::default()
            });
        let mut input = Default::default();
        let mut out = vec![];
        sample(&mut p, &mut input, 0, false, &mut out)?;
        sample(&mut p, &mut input, 10, true, &mut out)?;
        let wind = CharacterState::for_job(PriestState::HealWind);
        assert_eq!(p.runtime.action.state, wind);
        let healing: Vec<_> = p
            .effects
            .animations
            .iter()
            .filter(|e| e.path.contains("/healwind/heal"))
            .collect();
        assert_eq!(healing.len(), 8);
        for (i, e) in healing.into_iter().enumerate() {
            assert_eq!(e.animation.flip_type, (i != 2).then_some(3));
            assert_eq!(e.attached, i < 3);
            assert_eq!(e.animation.detach_on_finish, i >= 3);
            assert_eq!(e.ground, i >= 6);
            assert_eq!(e.layer as usize, i % 3 + 1);
        }
        assert!(p.usage.use_counts.get(&26).is_none());
        if cancel.is_none() {
            p.leave_room_objects(10)?;
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            assert!(p.usage.use_counts.get(&26).is_none());
            assert!(p.effects.animations.iter().all(|fx| !fx.attached));
            continue;
        }
        let mut phases = vec![];
        let mut jump_at = None;
        for now in (20..15000).step_by(20) {
            let jump = p.skill_environment.bindings.keys[&6].key;
            input.primary.set_key(jump, jump_at == Some(now));
            sample(&mut p, &mut input, now, false, &mut out)?;
            for msg in out
                .drain(..)
                .filter(|m| m.opcode == 0x1a && m.body.get(4) == Some(&26))
            {
                let (_, phase) = SkillTargetPacket::decode_heal_wind(&msg.body)?;
                if phase == 1 && cancel == Some(true) {
                    jump_at = Some(now + 20);
                }
                phases.push(phase);
            }
            if p.runtime.action.state != wind {
                assert_eq!(p.runtime.action.state, CharacterState::Standing);
                if let Some(jump) = jump_at {
                    assert_eq!(now, jump);
                }
                break;
            }
        }
        assert_eq!(phases, [0, 1, 2]);
        assert_eq!(p.usage.use_counts[&26], 1);
    }
    Ok(())
}

/// 从实际归零、受击倒地和落地进入死亡。圈选时施法者已是失活候选，队员仍应只收到一份名单。
#[test]
fn sacrifice_fatal_fall() -> Result<()> {
    let a = archive()?;
    let mut p = source(&a, 4, true, &[[25, 1]])?;
    let mut input = Default::default();
    let mut out = vec![];
    sample(&mut p, &mut input, 0, false, &mut out)?;
    p.runtime.assign_hp(0, true);
    assert!(p.runtime.hp.dead);
    scene(&mut p, 10);
    for now in (10..3500).step_by(10) {
        sample(&mut p, &mut input, now, false, &mut out)?;
    }
    assert_eq!(p.runtime.action.state, CharacterState::Dead);
    let packets: Vec<_> = out
        .iter()
        .filter(|m| m.opcode == 0x1a && m.body.get(4) == Some(&25))
        .collect();
    assert_eq!(packets.len(), 1);
    assert_eq!(
        SkillTargetPacket::decode_body(&packets[0].body)?.targets,
        [MEMBER, [0x112, 6]]
    );
    assert_eq!(p.usage.use_counts[&25], 1);
    Ok(())
}

/// 5AEC8E、5AED06 只在受体首次结算时乘场景倍率。切换武器与普通过门不重乘，MP 独立。
#[test]
fn sacrifice_recipient_clock() -> Result<()> {
    let a = archive()?;
    let mut p = source(&a, 1, true, &[[25, 1]])?;
    let mut t = member(&a)?;
    p.runtime.attributes.set_base("[physical defense]", 0)?;
    p.runtime.attributes.set_base("[magical defense]", 0)?;
    let s = &p.runtime.skills.skills[&25];
    let duration = s.level_data(0, s.level, None);
    let hp = s.level_data(1, s.level, None);
    let mp = s.level_data(2, s.level, None);
    t.runtime.controlling = true;
    t.skill_environment.controlling = true;
    t.skill_environment.network_identity = Some(MEMBER);
    t.runtime.assign_hp(1, true);
    t.usage.mp.value = 1;
    p.runtime.regeneration_scene.hp_scale = 2.;
    p.give_blessing(25, 0, Some(MEMBER))?;
    deliver(&mut [&mut p, &mut t])?;
    assert_eq!(t.effects.recovery.len(), 1);
    assert_eq!(t.effects.recovery[0].effect.offset[2], 60);
    t.runtime.regeneration_scene.hp_scale = 1.5;
    for now in [0, duration / 2, duration] {
        t.runtime.resources.now_ms = now;
        t.runtime
            .advance_hit_damage(&mut t.usage.mp, &mut t.skill_environment)?;
        t.runtime.regeneration_scene.hp_scale = 3.;
        if now == duration / 2 {
            t.leave_room_objects(now)?;
        }
    }
    assert_eq!(t.runtime.hp.value, 1 + hp * 3 / 2);
    assert_eq!(t.usage.mp.value, 1 + mp);
    assert!(t.runtime.damage.delayed.is_empty());
    p.give_blessing(25, 0, Some(MEMBER))?;
    deliver(&mut [&mut p, &mut t])?;
    assert_eq!(t.runtime.damage.delayed.len(), 2);
    t.clear_object_effects()?;
    assert!(t.runtime.damage.delayed.is_empty());
    assert!(t.effects.recovery.is_empty());
    Ok(())
}

/// 5DF3E0 和 5DF830 先记下原比例，再立即同步受体的当前值。重复扫描不能重新补给。
#[test]
fn melody_resource_ratios() -> Result<()> {
    use crate::character::{hp::HpOutput, player_skill_environment::PlayerSkillOutput};
    let a = archive()?;
    let mut caster = source(&a, 0, true, &[[19, 5], [24, 1]])?;
    let mut t = member(&a)?;
    t.skill_environment.network_identity = Some(MEMBER);
    let mut projection = StatusProjection::default();
    t.on_attributes_changed(true, false)?;
    let maxima = |p: &PlayerCharacter| -> Result<[i32; 2]> {
        Ok([
            p.runtime.attributes.integer("[hp max]")?,
            p.skill_environment.maximum_mp,
        ])
    };
    let base = maxima(&t)?;
    let current = |p: &PlayerCharacter| [p.runtime.hp.value, p.usage.mp.value];
    assert_eq!(current(&t), base);
    for id in [19, 24] {
        caster.give_blessing(id, 0, Some(MEMBER))?;
        deliver(&mut [&mut caster, &mut t])?;
        if projection.sync_actor_sources(&mut t, None)? {
            t.on_attributes_changed(true, false)?;
        }
        let raised = maxima(&t)?;
        assert!(raised[0] > base[0] && raised[1] > base[1]);
        assert_eq!(current(&t), raised, "满值受体，技能 {id}");
        assert!(matches!(t.runtime.hp_outputs.iter().find_map(|o| match o {
            HpOutput::Synchronize(p) => Some((p.identity, p.requested)),
            _ => None,
        }), Some((MEMBER, value)) if value == raised[0]));
        assert!(t.skill_environment.outputs.iter().any(|o|
            matches!(o, PlayerSkillOutput::Mp(p) if p.identity == MEMBER && p.value == raised[1])));
        t.runtime.hp_outputs.clear();
        t.skill_environment.outputs.clear();
        // 退场前的生命仍高于旧上限，若先钳制再取比例，结果会被算低。
        let last = [raised[0] - 1, raised[1] / 3];
        t.runtime.assign_hp(last[0], false);
        t.usage.mp.value = last[1];
        assert!(!projection.sync_actor_sources(&mut t, None)?);
        assert_eq!(current(&t), last);
        t.runtime.common_skills.disenchant();
        if projection.sync_actor_sources(&mut t, None)? {
            t.on_attributes_changed(true, false)?;
        }
        assert_eq!(maxima(&t)?, base);
        let expected = std::array::from_fn(|i| {
            ((last[i] as f32 / raised[i] as f32) * base[i] as f32).round() as i32
        });
        assert_eq!(current(&t), expected);
        t.runtime.hp_outputs.clear();
        t.skill_environment.outputs.clear();
        t.runtime.assign_hp(base[0], true);
        t.usage.mp.value = base[1];
    }
    Ok(())
}

/// 受体残血、空蓝，反复重挂、跨房、到期和死亡。除正常附加回调外，普通属性重算不能补给。
#[test]
fn melody_recast_and_expiry() -> Result<()> {
    use crate::character::hp::HpOutput;
    let a = archive()?;
    let mut caster = source(&a, 0, true, &[[19, 5]])?;
    let mut p = member(&a)?;
    let mut projection = StatusProjection::default();
    let base = p.runtime.attributes.integer("[hp max]")?;
    p.runtime.assign_hp(base / 3, true);
    p.usage.mp.value = 0;
    let mut old_max = base;
    for n in 0..2 {
        let old_hp = p.runtime.hp.value;
        p.runtime.hp_outputs.clear();
        caster.give_blessing(19, 0, Some(MEMBER))?;
        deliver(&mut [&mut caster, &mut p])?;
        assert!(projection.sync_maximum_bonus(&mut p)?);
        let new_max = p.runtime.attributes.integer("[hp max]")?;
        let at_base = (old_hp as f32 / old_max as f32 * base as f32).round() as i32;
        let raised = (at_base as f32 / base as f32 * new_max as f32).round() as i32;
        let sent = p
            .runtime
            .hp_outputs
            .iter()
            .filter_map(|o| match o {
                HpOutput::Synchronize(v) => Some(v.requested),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            sent,
            if n == 0 {
                vec![raised]
            } else {
                vec![at_base, raised]
            }
        );
        assert_eq!((p.runtime.hp.value, p.usage.mp.value), (raised, 0));
        old_max = new_max;
    }
    p.runtime.assign_hp(1, true);
    p.leave_room_objects(1)?;
    assert!(!projection.sync_maximum_bonus(&mut p)?);
    let duration = p
        .runtime
        .common_skills
        .timed_statuses(0)
        .find(|e| e.0 == 19)
        .unwrap()
        .1;
    for now in [duration - 1, duration] {
        p.runtime.resources.now_ms = now;
        crate::jobs::common::advance(
            &mut p.runtime, &mut p.skill_environment, &mut p.usage, &mut p.effects,
            &mut p.objects, &mut p.particles, &Default::default(),
        )?;
        assert_eq!(projection.sync_maximum_bonus(&mut p)?, now == duration);
        assert_eq!((p.runtime.hp.value, p.usage.mp.value), (1, 0));
    }
    assert_eq!(p.runtime.attributes.integer("[hp max]")?, base);
    caster.give_blessing(19, 0, Some(MEMBER))?;
    deliver(&mut [&mut caster, &mut p])?;
    projection.sync_maximum_bonus(&mut p)?;
    p.runtime.assign_hp(0, true);
    p.runtime.hp_outputs.clear();
    p.skill_environment.outputs.clear();
    p.runtime.common_skills.disenchant();
    assert!(projection.sync_maximum_bonus(&mut p)?);
    assert!(p.runtime.hp.dead && p.runtime.hp.value == 0);
    assert!(p.runtime.hp_outputs.is_empty() && p.skill_environment.outputs.is_empty());
    Ok(())
}

/// 19 与 24 竞争同一上限位置，45 另占一组。先换来源、再跨房，最终按原属性恢复。
#[test]
fn party_maximum_overlap() -> Result<()> {
    let a = archive()?;
    let mut one = source(&a, 0, true, &[[19, 5], [45, 1]])?;
    let mut two = source(&a, 3, true, &[[19, 6], [24, 2], [45, 2]])?;
    two.runtime.network_identity = Some([0x111, 7]);
    let mut t = member(&a)?;
    let mut projection = StatusProjection::default();
    let original = t.runtime.attributes.integer("[hp max]")?;
    for (id, owner) in [(19, &mut one), (24, &mut two)] {
        owner.give_blessing(id, 0, Some(MEMBER))?;
        owner.give_blessing(45, 0, Some(MEMBER))?;
        deliver(&mut [owner, &mut t])?;
        let c = &t.runtime.common_skills;
        assert_eq!(
            c.timed_statuses(0)
                .filter(|v| matches!(v.0, 19 | 24))
                .map(|v| v.0)
                .collect::<Vec<_>>(),
            [id]
        );
        assert_eq!(c.timed_statuses(0).filter(|v| v.0 == 45).count(), 1);
        let (_, values, _) = c.maximum_bonus().unwrap();
        let changes = c.changes().cloned().collect();
        projection.sync_character(&mut t, changes)?;
        assert_eq!(
            t.runtime.attributes.integer("[hp max]")?,
            original + values[0]
        );
    }
    t.leave_room_objects(1)?;
    assert!(t.runtime.common_skills.maximum_bonus().is_some());
    t.clear_object_effects()?;
    projection.sync_character(&mut t, Vec::new())?;
    assert_eq!(t.runtime.attributes.integer("[hp max]")?, original);
    Ok(())
}
