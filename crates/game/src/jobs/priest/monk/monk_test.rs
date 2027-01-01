//! 原包建立圣职者，使用控制席按键和观察席 05、1A 检查多阶段动作。
use super::*;
use crate::{
    character::StateRequest,
    input::BindingInputContext,
    jobs::{player::PlayerCharacter, priest::CNPriest},
};
use dnf_protocol::peer::SkillEffectPacket;
const OWNER: [u16; 2] = [0x121, 4];

/// 同版资源，不另造技能数值。
fn archive() -> Result<Archive> {
    crate::test_archive()
}

/// 用真实技能栏和修正器构造角色，角色进入状态前单独设置武器是否已插地。
fn actor(a: &Archive, kind: usize, mastery: u8, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [400., 230., 0.], kind, 0, 60, 2)?;
    let mut levels: Vec<_> = ACTIVE.iter().map(|&id| [id as u8, 1]).collect();
    levels.extend([13, 29, 32, 42, 46, 59, 60, 79, 80, 91].map(|id| [id, 1]));
    if mastery > 0 {
        levels.extend([14, 15, 16, 17, 18].map(|id| [id, mastery]));
    }
    p.install_skills(a, &levels)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.runtime.resources.facing = Direction::Right;
    p.objects.install_scene(OWNER, remote, [].into());
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 10,
            ..Default::default()
        });
    placed(&mut p, true)?;
    Ok(p)
}
/// 与武器物件落地使用同一允许表刷新入口。
fn placed(p: &mut PlayerCharacter, flag: bool) -> Result<()> {
    p.runtime.resources.motions.setCarryWeapon(!flag);
    p.runtime.refresh_availability(&CNPriest)
}
/// 原样接收请求，经同一验证和动作设置，不预先伪造当前职业状态。
fn enter(p: &mut PlayerCharacter, id: i32, phase: i32) -> Result<()> {
    let arguments = match id {
        56..=58 => vec![id],
        30 if phase > 0 => vec![phase, 1],
        30 | 4 | 77 | 78 => vec![phase],
        _ => vec![],
    };
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(action(id, phase).context("phase")?.0),
        arguments,
        priority: 1,
        sent: true,
    })
}
/// 保存上一个设备样本，分别覆盖单击、按住、松开和同一采样点的先后关系。
fn step(
    p: &mut PlayerCharacter,
    d: &mut BindingInputContext,
    t: i32,
    slot: Option<usize>,
) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    for (i, k) in b.shortcuts.iter().enumerate() {
        d.primary.set_key(*k, Some(i) == slot);
    }
    let held = b.sample(d, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()
}
/// 验证击打倍率取有效等级对应列，并保留当前装备武器修正。
fn check(p: &mut PlayerCharacter, id: i32, col: i32) {
    let s = &p.runtime.skills.skills[&id];
    assert_eq!(
        p.runtime.resources.motions.attack.damage_bonus + 100,
        s.attack_percent(col, Some(&mut p.skill_environment.modifier)),
        "skill {id} column {col}"
    );
}

/// 五种武器各测地下城及决斗场的插地门、精通门与派生攻击。
#[test]
fn weapon_motion_and_derivation() -> Result<()> {
    let a = archive()?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for kind in 0..5 {
        for pvp in [false, true] {
            let mut p = actor(&a, kind, 10, false)?;
            if pvp {
                p.install_pvp_skills(&a, &table, &[])?;
            }
            for flag in [false, true] {
                placed(&mut p, flag)?;
                for id in [2, 3, 4, 31, 75, 76, 77, 78] {
                    assert_eq!(
                        p.runtime.skills.skills[&id].enabled_for_state, flag,
                        "weapon {kind}, skill {id}"
                    );
                }
                assert!(p.runtime.skills.skills[&30].enabled_for_state);
            }
            for id in [56, 57, 58, 33] {
                enter(&mut p, if id == 33 { 2 } else { 3 }, 0)?;
                assert!(
                    p.runtime.skills.skills[&id].enabled_for_state,
                    "derivative {id}"
                );
                enter(&mut p, id, 0)?;
                check(&mut p, id, 0);
                assert!(p.runtime.skill_effects.quick_parry.is_some());
                assert!(enter(&mut p, id, 0).is_err());
                if id == 57 {
                    let s = &p.runtime.skills.skills[&id];
                    assert_eq!(
                        p.runtime.resources.motions.attack.active_status[0].duration,
                        s.level_data(4, s.level, Some(&mut p.skill_environment.modifier))
                    );
                }
            }
            for id in [31, 75, 76, 77, 78, 4] {
                enter(&mut p, id, 0)?;
                check(&mut p, id, 0);
                if matches!(id, 77 | 78 | 4) {
                    enter(&mut p, id, 1)?;
                    if id == 77 {
                        check(&mut p, 17, 0);
                    } else {
                        check(&mut p, id, 1);
                    }
                    if id == 78 {
                        enter(&mut p, id, 2)?;
                        check(&mut p, 17, 1);
                    }
                    assert!(enter(&mut p, id, 1).is_err());
                }
            }
        }
    }
    Ok(())
}
/// 武器离手后由快捷键俯冲，长按不重入，松开后可用原命令发动腹拳。
#[test]
fn weave_keys_and_charge_once() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 2, 0, false)?;
    p.runtime.skill_input.entries[0] = Some(2);
    p.runtime.skill_input.entries[1] = Some(57);
    placed(&mut p, true)?;
    let mut d = BindingInputContext::default();
    step(&mut p, &mut d, 0, None)?;
    // 已经在房间中等待较长时间，状态起点绝不能从人物创建之初开始计算。
    let wait = 4300;
    step(&mut p, &mut d, wait, None)?;
    step(&mut p, &mut d, wait + 16, Some(0))?;
    assert_eq!(p.runtime.action.state.job::<State>(), Some(State::Ducking));
    let end = p.priest_actions.monk.as_ref().unwrap().end_ms;
    assert!(end > 0);
    assert!(!p.runtime.skills.skills[&33].enabled_for_state);
    step(&mut p, &mut d, wait + 32, Some(0))?;
    assert!(p.runtime.elapsed_ms() > 0);
    step(&mut p, &mut d, wait + 48, None)?;
    step(&mut p, &mut d, wait + 64, Some(1))?;
    assert_eq!(
        p.runtime.action.state.job::<State>(),
        Some(State::DuckingAttack)
    );
    check(&mut p, 57, 0);
    Ok(())
}
/// 1A 仅调整当前 45 的剩余命中计时，重包不重启阶段、错误席位和越段拒收。
#[test]
fn jab_peer_and_repeat() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 3, 10, true)?;
    let mut message = SkillEffectPacket {
        identity: OWNER,
        skill: 78,
        data: 3.125f32.to_le_bytes(),
    };
    assert!(!p.receive_machine_jab(message.clone())?);
    enter(&mut p, 78, 0)?;
    assert!(enter(&mut p, 78, 2).is_err());
    assert!(p.receive_machine_jab(message.clone())?);
    let limit = p.priest_actions.monk.as_ref().unwrap().jab.attacks.getEventMaxCount();
    assert!(limit > 0);
    p.priest_actions.monk.as_mut().unwrap().jab.attacks.resetInstant(0);
    assert!(p.priest_actions.monk.as_mut().unwrap().jab.attacks.isOnEvent(1000));
    assert!(p.receive_machine_jab(message.clone())?);
    assert_eq!(p.priest_actions.monk.as_ref().unwrap().jab.attacks.count(), 1);
    assert_eq!(p.priest_actions.monk.as_ref().unwrap().jab.attacks.getEventMaxCount(), limit);
    assert!(p.take_machine_jab().is_none());
    message.identity[1] += 1;
    assert!(!p.receive_machine_jab(message.clone())?);
    message.identity = OWNER;
    message.data = f32::NAN.to_le_bytes();
    assert!(!p.receive_machine_jab(message.clone())?);
    enter(&mut p, 78, 1)?;
    message.data = 3.125f32.to_le_bytes();
    assert!(!p.receive_machine_jab(message)?);
    Ok(())
}

/// 检查 75B4A0 高度边界、主体副本不变，以及 7649E1 的 15 原参数在控制席和观察席各消费一次。
#[test]
fn crush_contact_and_wave() -> Result<()> {
    use crate::combat::character_hit::HitCharacter;
    use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};
    let a = archive()?;
    let mut p = actor(&a, 4, 1, false)?;
    let mut remote = actor(&a, 4, 1, true)?;
    enter(&mut p, 76, 0)?;
    enter(&mut remote, 76, 0)?;
    let skill = &p.runtime.skills.skills[&76];
    let m = &mut p.skill_environment.modifier;
    let height = skill.static_data(1, Some(m));
    let rate = skill.static_data(0, Some(m));
    let normal = skill.attack_percent(0, Some(m));
    let param = skill.fixed_damage(1, Some(m));
    for (z, expected) in [(height, normal * (100 + rate) / 100), (height + 1, normal)] {
        let mut info = p.runtime.resources.motions.attack.clone();
        p.adjust_damage_pose_attack(&mut info, z);
        assert_eq!(info.damage_bonus + 100, expected);
        assert_eq!(
            p.runtime.resources.motions.attack.damage_bonus + 100,
            normal
        );
    }
    let mut d = BindingInputContext::default();
    for t in (1..=1600).step_by(16) {
        step(&mut p, &mut d, t, None)?;
        if !p.objects.instances.is_empty() {
            break;
        }
    }
    let mut out = vec![];
    p.objects.publish_creations(0, &mut out)?;
    assert_eq!(out.len(), 1);
    let pkt = StationaryObjectPacket::<0>::decode_body(&out[0].body)?;
    assert_eq!(pkt.index, 24024);
    assert_eq!(pkt.parameter, param);
    assert_eq!(pkt.direction, ObjectDirection::Neutral);
    assert!(!remote.receive_skill_object(pkt.clone(), 1, 0)?);
    assert!(remote.receive_skill_object(pkt.clone(), 0, 0)?);
    assert!(!remote.receive_skill_object(pkt, 0, 0)?);
    for seat in [&p, &remote] {
        assert_eq!(seat.objects.instances.len(), 1);
        assert_eq!(
            seat.objects.instances[0].attack.as_ref().unwrap().damage,
            param as f32
        );
    }
    Ok(())
}

/// 破碎之锤要求先离开旧的受击阶段；未命中者、重复落地和两秒边界均不触发第二个 15。
#[test]
fn hammer_landing_and_room() -> Result<()> {
    use dnf_protocol::peer::StationaryObjectPacket;
    let a = archive()?;
    let mut p = actor(&a, 1, 10, false)?;
    let mut remote = actor(&a, 1, 10, true)?;
    let target = [0x222, 5];
    for seat in [&mut p, &mut remote] {
        enter(seat, 3, 0)?;
        enter(seat, 33, 0)?;
        seat.jump_contact(target, true, 7);
        seat.check_landing(target, [255, 232, 0], true, 12)?;
        seat.check_landing([0x222, 6], [255, 232, 0], true, 16)?;
        assert!(seat.objects.instances.is_empty());
        seat.check_landing(target, [255, 232, 40], false, 40)?;
        seat.check_landing(target, [255, 232, 0], true, 120)?;
        seat.check_landing(target, [255, 232, 0], true, 132)?;
    }
    assert!(remote.objects.instances.is_empty());
    let mut out = vec![];
    p.objects.publish_creations(0, &mut out)?;
    assert_eq!(out.len(), 1);
    let pkt = StationaryObjectPacket::<0>::decode_body(&out[0].body)?;
    assert_eq!(pkt.index, 24006);
    assert_eq!(pkt.position, [255, 232, 0]);
    assert!(remote.receive_skill_object(pkt.clone(), 0, 132)?);
    assert!(!remote.receive_skill_object(pkt, 0, 133)?);
    remote.leave_room_objects(140)?;
    assert!(!handles(remote.runtime.action.state));
    let mut expired = actor(&a, 0, 0, false)?;
    enter(&mut expired, 3, 0)?;
    enter(&mut expired, 33, 0)?;
    expired.jump_contact(target, false, 0);
    expired.check_landing(
        target,
        [255, 232, 0],
        true,
        expired.runtime.resources.now_ms + 2000,
    )?;
    assert!(expired.objects.instances.is_empty());
    Ok(())
}

/// 75DA40 正向有效命中才改变本次剩余比例，手动派生另受技巧精通限制。
#[test]
fn holy_counter_guard() -> Result<()> {
    use crate::combat::{
        character_hit::{DefenseHit, HitCharacter},
        defense_response::DefenseResponse,
    };
    let a = archive()?;
    let mut p = actor(&a, 0, 0, false)?;
    placed(&mut p, false)?;
    enter(&mut p, 30, 0)?;
    assert!(enter(&mut p, 30, 1).is_err());
    let mut attack = p.runtime.resources.motions.attack.clone();
    attack.damage = 100.;
    let s = &p.runtime.skills.skills[&30];
    let reduced = 100 - s.level_data(1, s.level, Some(&mut p.skill_environment.modifier));
    for (direction, stuck, expected) in [
        (Direction::Right, false, 100),
        (Direction::Left, true, 100),
        (Direction::Left, false, reduced),
    ] {
        let hit = DefenseHit {
            attack: &attack,
            direction,
            stuck,
            contact: crate::collision::CollisionBox::from_bounds([0, 0, 0, 1, 1, 1]),
            seed: None,
            attacker_flags: 0,
        };
        p.before_defense(hit)?;
        let mut effect = DefenseResponse {
            kind: 0,
            damage_percent: 100,
        };
        p.priest_actions.monk
            .as_ref()
            .unwrap()
            .defend(&p.runtime, &mut p.skill_environment.modifier, &mut effect);
        assert_eq!(effect.damage_percent, expected);
        p.after_defense([0x222, 2])?;
    }
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(State::HolyCounter),
        arguments: vec![1, 0],
        priority: 1,
        sent: true,
    })?;
    check(&mut p, 30, 0);
    Ok(())
}

/// 按 CHR 原表核查每类武器、插地前后及换装后实际使用的 MP、冷却和命中速度资料。
#[test]
fn weapon_cost_and_switch() -> Result<()> {
    let a = archive()?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 4)?;
    let mut p = actor(&a, 0, 10, false)?;
    let mut levels: Vec<_> = ACTIVE.into_iter().map(|id| [id as u8, 1]).collect();
    levels.extend([[13, 1], [35, 1], [37, 1], [90, 1]]);
    p.install_skills(&a, &levels)?;
    for kind in [0, 1, 2, 3, 4, 0] {
        p.change_weapon(&a, &chr, kind)?;
        let row = chr
            .weapon_skill_info
            .as_ref()
            .context("weapon skill info")?[kind]
            .parameters
            .map(|x| x as f32);
        for flag in [false, true] {
            placed(&mut p, flag)?;
            assert_eq!(p.skill_environment.weapon_multipliers, row);
            for (id, s) in &p.runtime.skills.skills {
                if !ACTIVE.contains(id) && !matches!(*id, 13 | 35 | 37 | 90) {
                    continue;
                }
                let physical = matches!(*id,4|31|33|56..=58|75..=78);
                let mp = if physical { row[0] } else { 1. };
                let cool = if physical { row[1] } else { 1. };
                let mut owner = p.skill_environment.owner();
                let base_mp = s.mp_cost(-1, None)?;
                let base_cool = s.cool_time(-1, None)?;
                let want_mp = crate::numeric::truncate_i32(
                    f64::from(base_mp) * f64::from(owner.skill_mp_multiplier * s.mp_cost_rate * mp),
                );
                let want_cool = crate::numeric::truncate_i32(
                    f64::from(crate::numeric::truncate_i32(
                        f64::from(base_cool) * f64::from(cool),
                    )) * f64::from(owner.cool_time_multiplier),
                );
                assert_eq!(
                    s.mp_cost(-1, Some(&mut owner))?,
                    want_mp,
                    "weapon {kind} skill {id} MP"
                );
                assert_eq!(
                    s.cool_time(-1, Some(&mut owner))?,
                    want_cool,
                    "weapon {kind} skill {id} cooldown"
                );
            }
        }
    }
    Ok(())
}

/// 观察席跳帧与本地控制共用主体时钟，印证两组三段切换，无新的技能消费。
#[test]
fn combination_phases_and_cancel() -> Result<()> {
    let a = archive()?;
    for id in [31, 75] {
        let mut p = actor(&a, 1, 10, false)?;
        enter(&mut p, id, 0)?;
        let mut d = BindingInputContext::default();
        let mut hits = vec![];
        if id == 75 {
            let slots = &p.priest_actions.monk.as_ref().unwrap().layers;
            for (i, flip) in [(1, None), (2, None), (3, Some(3))] {
                let key = format!("heavenlycombination/effect{i}");
                let layer = &p.effects.animations[slots[key.as_str()]];
                assert!(layer.attached);
                assert_eq!(layer.animation.flip_type, flip);
                assert_eq!(layer.offset, if i == 3 { [124, -59] } else { [0, 0] });
            }
        }
        for t in (1..=2500).step_by(10) {
            step(&mut p, &mut d, t, None)?;
            if !handles(p.runtime.action.state) {
                break;
            }
            let index = p.priest_actions.monk.as_ref().unwrap().hit;
            if hits.last() != Some(&index) {
                hits.push(index);
                check(&mut p, id, index as i32);
            }
            if index == 2 && id == 31 {
                for cancel in [2, 3] {
                    assert!(p.runtime.skills.skills[&cancel].enabled_for_state);
                }
            }
        }
        assert_eq!(hits, vec![0, 1, 2]);
        assert!(p.runtime.skill_effects.quick_parry.is_none());
    }
    Ok(())
}

/// 控制席逐帧发快捷键。观察席只收真实 19、05、1A，按住和释放不能重复扣费。
#[test]
fn jab_party_notifications() -> Result<()> {
    use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, ObjectMessage};
    let a = archive()?;
    let map = crate::world::CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for kind in 0..5 {
        let mut p = actor(&a, kind, 10, false)?;
        let mut q = actor(&a, kind, 10, true)?;
        let entries = &mut p.runtime.skill_input.entries;
        if let Some(i) = entries.iter().position(|id| *id == Some(78)) {
            entries.swap(0, i);
        } else {
            entries[0] = Some(78);
        }
        placed(&mut p, true)?;
        let mut d = BindingInputContext::default();
        let mut uses = 0;
        let mut rates = 0;
        let mut phases = vec![];
        // 恢复时钟可能在循环中补回 MP，扣费次数比对 5631F0 记录的消费累计。
        let mut consumed = None;
        let jab = CharacterState::for_job(State::MachineGunJab);
        for t in (0..=6000).step_by(10) {
            let b = &mut p.skill_environment.bindings;
            let press = t == 10 || t > 10 && p.runtime.action.state == jab && t % 80 < 40;
            d.primary.set_key(b.shortcuts[0], press);
            let held = b.sample(&mut d, &mut p.runtime, true);
            p.update(t, &held, None)?;
            q.update(t, &Default::default(), None)?;
            let mut wire = vec![];
            p.apply_notifications(Some(&mut wire))?;
            for msg in wire {
                if msg.opcode == CHANGE_SKILL_EFFECT {
                    let rate = SkillEffectPacket::<4>::decode_body(&msg.body)?;
                    assert_eq!(rate.skill, 78);
                    assert!(q.receive_machine_jab(rate)?);
                    assert!(q.receive_machine_jab(rate)?);
                    assert_eq!(
                        q.priest_actions.monk.as_ref().unwrap().jab.attacks.count(),
                        p.priest_actions.monk.as_ref().unwrap().jab.attacks.count()
                    );
                    rates += 1;
                    continue;
                }
                let packet = ObjectMessage::decode(&msg, [0; 2], OWNER, |_| None)?
                    .context("monk message")?;
                match &packet {
                    ObjectMessage::State(s) if s.state == 45 => phases.push(s.arguments.clone()),
                    ObjectMessage::UseSkill(s) => {
                        assert_eq!(s.skill, 78);
                        uses += 1;
                    }
                    _ => {}
                }
                assert!(q.receive_object(packet, 1, &map, &mut None)?);
            }
            assert_eq!(
                p.runtime.action.state, q.runtime.action.state,
                "weapon {kind}, t={t}"
            );
            if p.runtime.action.state == jab {
                let mp = *consumed.get_or_insert(p.skill_environment.consumed_mp);
                assert!(mp > 0);
                assert_eq!(mp, p.skill_environment.consumed_mp);
            } else if !phases.is_empty() {
                break;
            }
        }
        assert_eq!(uses, 1);
        assert!(rates > 0);
        assert_eq!(phases, vec![vec![0], vec![1], vec![2]], "weapon {kind}");
    }
    Ok(())
}

/// 循环只刷新本轮击打序号，原来的场地和附层复用到终结拳结束，再次按技能也不多收材料。
#[test]
fn hurricane_loop_and_links() -> Result<()> {
    let a = archive()?;
    for repeat in [false, true] {
        let mut p = actor(&a, 0, 10, false)?;
        let linked = &p.runtime.common_skills.linked_changes[&14];
        assert_eq!(linked.len(), 1);
        assert_eq!(linked[0].kind, 11);
        let passive = &p.runtime.skills.skills[&14];
        assert_eq!(
            linked[0].value,
            passive.level_data(0, passive.level, Some(&mut p.skill_environment.modifier)) as f32
        );
        p.runtime.skill_input.entries[0] = Some(4);
        let mut d = BindingInputContext::default();
        step(&mut p, &mut d, 0, None)?;
        let mut count = 0;
        let mut limit = 0;
        let mut finish = false;
        for now in (10..=6500).step_by(10) {
            let tap = now == 10 || (repeat && now % 60 == 0);
            step(&mut p, &mut d, now, tap.then_some(0))?;
            let m = p.priest_actions.monk.as_ref().unwrap();
            let live = p
                .effects
                .animations
                .iter()
                .filter(|e| e.attached && e.path.contains("hurricaneroll/area"))
                .count();
            if m.skill != 4 {
                assert_eq!(live, 0);
                assert!(m.pull.is_none());
                break;
            }
            assert_eq!(live, 4);
            assert!(m.pull.is_some());
            if m.phase == 0 {
                count = count.max(m.hit as i32 + 1);
                limit = m.end_ms;
            } else {
                finish = true;
            }
        }
        assert!(finish);
        assert!(count > 1 && count <= limit);
        if repeat {
            assert_eq!(count, limit);
        }
    }
    Ok(())
}

/// 4E24F0 先查蓝拳 91，实际穿戴与单件说明都读取同一 EQU 和 SKL。强化跨整三级才改变等级权重。
#[test]
fn light_armor_mastery() -> Result<()> {
    use crate::character::{equipment::EquipmentRules, mastery::ArmorChange};
    use dnf_protocol::player::EquippedItem;
    let a = archive()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let fields = dnf_pvf::equipment::ItemFields::parse(
        &a.read("equipment/character/common/shoulder/larmor/shd_gravity.equ")?,
    )?;
    let mut p = actor(&a, 2, 10, false)?;
    let id = 14907;
    let slot = catalog.get(id)?.slot;
    let mut changes = vec![];
    for attribute in [0, 2, 3] {
        let (mastery, preview) =
            ArmorChange::for_item(&a, 4, slot, &fields, attribute, |id| matches!(id, 91 | 172))?
                .unwrap();
        assert_eq!(mastery, Some(91));
        let piece = EquippedItem {
            slot,
            id,
            additional: 0,
            attribute,
            durability: 1,
            look: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let mut bonuses = rules.collect(&a, &catalog, 4, &[piece])?;
        let mut plain = p.runtime.attributes.clone();
        bonuses.apply(&mut plain)?;
        bonuses.refresh_mastery(&mut p)?;
        let mut effective = p.runtime.attributes.clone();
        bonuses.apply(&mut effective)?;
        for (tag, points) in [
            ("[physical attack]", preview.strength),
            ("[physical defense]", preview.vitality),
            ("[hit recovery]", preview.recovery),
        ] {
            assert!(points > 0.);
            assert_eq!(
                effective.get(tag)?.base - plain.get(tag)?.base,
                points as i32,
                "{tag} +{attribute}"
            );
        }
        changes.push(preview);
    }
    assert_eq!(changes[0], changes[1]);
    assert!(changes[2].strength > changes[1].strength);
    assert_eq!(
        ArmorChange::for_item(&a, 4, slot, &fields, 0, |id| id == 172)?
            .unwrap()
            .0,
        Some(172)
    );
    assert!(ArmorChange::for_item(&a, 4, slot, &fields, 0, |_| false)?.is_none());
    Ok(())
}

/// 75BC00 只在对应帧时钟内加回避，硬拳精通按每段自身的起始帧生效，退出时不得覆盖下一动作。
#[test]
fn armor_and_parry() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 1, 10, false)?;
    enter(&mut p, 75, 0)?;
    let mut d = BindingInputContext::default();
    let mut windows = [false; 3];
    let mut evaded = false;
    for now in (0..=2200).step_by(5) {
        step(&mut p, &mut d, now, None)?;
        let m = p.priest_actions.monk.as_ref().unwrap();
        if m.skill != 75 {
            break;
        }
        if m.armor {
            windows[m.hit] = true;
            assert_eq!(p.runtime.resources.motions.damage_type(), 1);
        }
        let (limit, points) = p.runtime.skill_effects.quick_parry.unwrap();
        let (_, body) = p.runtime.resources.motions.getCurrentAnimation().unwrap();
        let elapsed = body.frame_start_ms.wrapping_add(body.frame_elapsed_ms());
        let applied = p.runtime.stuck_defense(false)?;
        p.runtime.skill_effects.quick_parry = None;
        let base = p.runtime.stuck_defense(false)?;
        p.runtime.skill_effects.quick_parry = Some((limit, points));
        let extra = if elapsed <= limit {
            points as f32 * 0.1
        } else {
            0.
        };
        evaded |= applied > base;
        assert_eq!(applied, f64::from(base as f32 + extra));
    }
    assert!(evaded);
    assert_eq!(windows, [true; 3]);
    assert!(p.runtime.skill_effects.quick_parry.is_none());
    assert!(!p.priest_actions.monk.as_ref().unwrap().armor);
    Ok(())
}

/// 75 两拳只移动命中者的指定纵轴。4 和 78 随面向投影吸附点，排除友方、固定物和过高对象。
#[test]
fn contact_and_field_pulls() -> Result<()> {
    use crate::character::{equipment_effects::AuraActor, pull::PullActor};
    use crate::combat::target_kind::TargetKind;
    let a = archive()?;
    let enemy = [0x211, 42];
    let unit = |identity, team, position, fixture| PullActor {
        point: AuraActor {
            identity,
            position,
            team,
            excluded: false,
        },
        kind: TargetKind::Normal,
        fixture,
    };
    for id in [4, 78] {
        for facing in [Direction::Left, Direction::Right] {
            let mut p = actor(&a, 1, 10, false)?;
            p.runtime.resources.facing = facing;
            enter(&mut p, id, 0)?;
            let pos = p.runtime.position();
            let field = p.priest_actions.monk.as_ref().unwrap().pull.as_ref().unwrap();
            let offset = field.offset;
            let above = [pos[0], pos[1], field.maximum_z + 1];
            let units = [
                unit(OWNER, 0, pos, false),
                unit(enemy, 1, pos, false),
                unit([0x111, 2], 0, pos, false),
                unit([0x211, 3], 1, pos, true),
                unit([0x211, 4], 1, above, false),
            ];
            let mut out = vec![];
            assert!(p.needs_pull_targets());
            p.collect_pulls(0, &units, &mut out);
            p.collect_pulls(100, &units, &mut out);
            assert_eq!(out.len(), 1);
            let (recipient, [dx, dy]) = out[0];
            assert_eq!(recipient, enemy);
            assert_eq!(dy, 0);
            assert_eq!(dx.signum(), if facing == Direction::Left { -1 } else { 1 });
            assert_eq!(
                p.priest_actions.monk.as_ref().unwrap().pull.as_ref().unwrap().offset,
                offset
            );
        }
    }
    for side in [-1, 1] {
        let mut p = actor(&a, 4, 10, false)?;
        enter(&mut p, 75, 0)?;
        let mut d = BindingInputContext::default();
        let mut tested = vec![];
        for now in (10..2000).step_by(10) {
            step(&mut p, &mut d, now, None)?;
            let m = p.priest_actions.monk.as_mut().unwrap();
            if m.skill != 75 || m.hit >= 2 {
                break;
            }
            if tested.last() == Some(&m.hit) {
                continue;
            }
            tested.push(m.hit);
            let [x, y, z] = p.runtime.position();
            let pos = [x + 40, y + side * 20, z];
            m.body_hit(&p.runtime, enemy, pos)?;
            let expected = (m.hit == 0) == (side > 0);
            assert_eq!(p.needs_pull_targets(), expected);
            let actor = unit(enemy, 1, pos, false);
            let mut out = vec![];
            p.collect_pulls(now + 50, &[actor], &mut out);
            if expected {
                assert_eq!(out.len(), 1);
                assert_eq!(
                    (out[0].0, out[0].1[0], out[0].1[1].signum()),
                    (enemy, 0, -side)
                );
            } else {
                assert!(out.is_empty());
            }
            p.collect_pulls(now + 51, &[], &mut out);
            assert!(!p.needs_pull_targets());
        }
        assert_eq!(tested, [0, 1]);
    }
    Ok(())
}

/// 4DC850 的六对普通攻击强制真按键验证。46 只在测试角色预先持有时生效，不改变导师表。
#[test]
fn normal_attack_cancels() -> Result<()> {
    let a = archive()?;
    for (skill, passive) in [(31, 32), (4, 46), (2, 59), (3, 60), (77, 79), (78, 80)] {
        for (learned, planted) in [(false, true), (true, false), (true, true)] {
            let mut p = actor(&a, 2, 0, false)?;
            let mut levels = vec![[13, 1], [29, 1], [skill, 1]];
            if learned {
                levels.push([passive, 1]);
            }
            p.install_skills(&a, &levels)?;
            placed(&mut p, planted)?;
            let skill = i32::from(skill);
            p.runtime.skill_input.entries.fill(None);
            p.runtime.skill_input.entries[0] = Some(skill);
            let mut keys = BindingInputContext::default();
            let attack = p.skill_environment.bindings.keys[&5].key;
            keys.primary.set_key(attack, true);
            step(&mut p, &mut keys, 1, None)?;
            keys.primary.set_key(attack, false);
            step(&mut p, &mut keys, 11, None)?;
            assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
            let used = p.skill_environment.consumed_mp;
            step(&mut p, &mut keys, 21, Some(0))?;
            let allowed = planted && learned;
            let expected = if allowed {
                CharacterState::for_job(action(skill, 0).unwrap().0)
            } else {
                CharacterState::NormalAttack
            };
            assert_eq!(
                p.runtime.action.state, expected,
                "技能 {skill} 强制 {learned} 离手 {planted}"
            );
            assert_eq!(
                p.skill_environment.consumed_mp > used,
                allowed,
                "技能 {skill} MP"
            );
        }
    }
    Ok(())
}

/// 779930 先清后写当前等级对应的一行。零级按 7799AB 撤下整个附加。
fn technical_row(p: &mut PlayerCharacter, level: i32) {
    let r = &p.runtime;
    let skill = &r.skills.skills[&14];
    assert_eq!(skill.level, level);
    let current = r.common_skills.linked_changes.get(&14);
    if level == 0 {
        assert!(current.is_none());
        return;
    }
    let expected = skill.level_data(0, level, Some(&mut p.skill_environment.modifier)) as f32;
    let rows = current.expect("缺失技巧精通常驻移速");
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].kind, rows[0].percent, rows[0].value),
        (11, false, expected)
    );
}

/// 复现审阅第七项。新场景清理撤销临时来源，不得吞掉常驻能力或复制它。两次刷新均取实际运动速度。
#[test]
fn technical_reenter() -> Result<()> {
    use crate::character::equipment_effects::StatusProjection;
    let a = archive()?;
    for remote in [false, true] {
        let mut p = actor(&a, 2, 10, remote)?;
        placed(&mut p, false)?;
        let mut projection = StatusProjection::default();
        let mut baseline = p.runtime.attributes.clone();
        let value =
            p.runtime.skills.skills[&14].level_data(0, 10, Some(&mut p.skill_environment.modifier));
        baseline.add_multiplier("[move speed]", value as f32 * 0.001, 1.)?;
        let expected = baseline.action_speed("[move speed]")?;
        let before = p.runtime.resources.attributes.movement_speed;
        assert!(expected > before);
        for n in 0..3 {
            if n == 1 {
                crate::jobs::priest::will_driver::WillDriver::place(
                    &mut p.runtime,
                    &mut p.skill_environment.modifier,
                )?;
                assert!(p.runtime.common_skills.linked_changes.contains_key(&13));
                let changes = p.runtime.common_skills.changes().cloned().collect();
                assert!(projection.sync_character(&mut p, changes)?);
                p.on_attributes_changed(true, false)?;
                assert!(p.runtime.resources.attributes.movement_speed > expected);
            }
            if n > 0 {
                p.clear_object_effects()?;
                assert!(p.runtime.resources.motions.isCarryWeapon());
                assert!(!p.runtime.common_skills.linked_changes.contains_key(&13));
            }
            let changes = p.runtime.common_skills.changes().cloned().collect();
            if projection.sync_character(&mut p, changes)? {
                p.on_attributes_changed(true, false)?;
            }
            assert_eq!(
                p.runtime.resources.attributes.movement_speed, expected,
                "进场 {n} 观察席 {remote}"
            );
            technical_row(&mut p, 10);
        }
    }
    Ok(())
}

/// 技能重装、装备加级、动作临时加级与站立撤销共用有效等级。圣骑士自身的抗性和能力不受影响。
#[test]
fn technical_levels() -> Result<()> {
    use crate::character::character_entry::SkillLevelAdjustment;
    let a = archive()?;
    let mut p = actor(&a, 0, 1, false)?;
    for level in [1, 4, 0, 3] {
        let mut skills = vec![[54, 1], [97, 1], [98, 1]];
        if level != 0 {
            skills.push([14, level]);
        }
        p.install_skills(&a, &skills)?;
        technical_row(&mut p, level.into());
        let other = p.runtime.common_skills.passive.clone();
        let resistance = p.runtime.common_skills.skill_resistances.clone();
        assert!(!other.is_empty() && !resistance.is_empty());
        p.clear_object_effects()?;
        technical_row(&mut p, level.into());
        assert_eq!(p.runtime.common_skills.passive, other);
        assert_eq!(p.runtime.common_skills.skill_resistances, resistance);
    }
    p.install_skills_with_equipment(
        &a,
        &[[14, 3]],
        &[SkillLevelAdjustment {
            job: 4,
            skill: 14,
            amount: 2,
        }],
    )?;
    technical_row(&mut p, 5);
    p.equipment_skill_level("priest", 14, 2);
    technical_row(&mut p, 7);
    p.equipment_skill_level("priest", 14, -1);
    technical_row(&mut p, 6);
    p.receive_state(&StateRequest {
        state: CharacterState::Standing,
        arguments: vec![],
        priority: 1,
        sent: true,
    })?;
    technical_row(&mut p, 5);
    let original = p.runtime.common_skills.linked_changes[&14][0].value;
    // 用可区分的测试增量检查 L0 按现穿重新读取，不能沿用上次入场的缓存值。
    p.skill_environment.modifier.slots[9]
        .equipment
        .push(crate::skill::SkillModification {
            job: 4,
            skill: 14,
            index: 0,
            operation: 0,
            amount: 7,
            source: crate::skill::SkillDataSource::LevelInfo,
            mode: 14,
        });
    p.clear_object_effects()?;
    assert_eq!(
        p.runtime.common_skills.linked_changes[&14][0].value,
        original + 7.
    );
    p.skill_environment.modifier.slots[9].equipment.pop();
    p.clear_object_effects()?;
    assert_eq!(
        p.runtime.common_skills.linked_changes[&14][0].value,
        original
    );
    Ok(())
}

/// 5B0DD4 乘法后的增量先单精度写回，再由 46F2F0 加入原倍率。合并两步会改变 4C94B0 的截断。
#[test]
fn technical_speed_rounding() -> Result<()> {
    use crate::character::equipment_effects::StatusProjection;
    let a = archive()?;
    let mut p = actor(&a, 0, 10, false)?;
    placed(&mut p, false)?;
    // 选择能区分两种舍入方式的初始倍率。技能列仍从本地数据读取。
    let initial = 1.04_f32;
    p.runtime
        .attributes
        .set_multiplier("[move speed]", initial)?;
    p.equipment_skill_level("priest", 14, 2);
    technical_row(&mut p, 12);
    let amount =
        p.runtime.skills.skills[&14].level_data(0, 12, Some(&mut p.skill_environment.modifier));
    let mut expected = p.runtime.attributes.get("[move speed]")?;
    expected.multiplier += amount as f32 * 0.001;
    let changes = p.runtime.common_skills.changes().cloned().collect();
    let mut projection = StatusProjection::default();
    assert!(projection.sync_character(&mut p, changes)?);
    p.on_attributes_changed(true, false)?;
    assert_eq!(
        p.runtime.resources.attributes.movement_speed,
        expected.integer()
    );
    assert_eq!(
        p.runtime.attributes.get("[move speed]")?.multiplier,
        expected.multiplier
    );
    Ok(())
}

/// 6C801B → 4770B0。以同版物件的实际段值和期限创建独立的第十一项变化。
fn drake_slow(a: &Archive) -> Result<(i32, dnf_pvf::equipment::ChangeStatus)> {
    let def = crate::passive_object::ObjectDefinition::load(a, 30396)?;
    let data = &def.document.int_data;
    Ok((
        data[1],
        crate::global::status::CreateChangeStatus(11, false, data[0] as f32),
    ))
}

/// 两个同类速度来源从安装到最终 4C94B0 逐项核对。正序和逆序不能化成总和一次写回。
#[test]
fn edge_monk_order() -> Result<()> {
    use crate::character::equipment_effects::StatusProjection;
    let a = archive()?;
    let (duration, slow) = drake_slow(&a)?;
    for remote in [false, true] {
        let mut p = actor(&a, 2, 10, remote)?;
        placed(&mut p, false)?;
        let mut projection = StatusProjection::default();
        let base = p.runtime.attributes.get("[move speed]")?;
        let skill = &p.runtime.skills.skills[&14];
        let bonus =
            skill.level_data(0, skill.level, Some(&mut p.skill_environment.modifier)) as f32;
        let mut check = |p: &mut PlayerCharacter, order: &[f32]| -> Result<()> {
            let rows: Vec<_> = p.runtime.common_skills.changes().cloned().collect();
            let actual = rows
                .iter()
                .filter(|c| c.kind == 11)
                .map(|c| c.value)
                .collect::<Vec<_>>();
            if projection.sync_actor_sources(p, None)? {
                p.on_attributes_changed(true, false)?;
            }
            let mut expected = base;
            for value in order {
                expected.multiplier += value * 0.001;
            }
            assert_eq!(
                p.runtime.resources.attributes.movement_speed,
                expected.integer(),
                "初值 {base:?} 观察端 {remote} 顺序 {actual:?} 预期 {order:?}"
            );
            assert_eq!(actual, order);
            assert_eq!(
                p.runtime.attributes.get("[move speed]")?.multiplier,
                expected.multiplier
            );
            Ok(())
        };
        check(&mut p, &[bonus])?;
        p.runtime
            .common_skills
            .append_timed_changes(30396, 50, duration, vec![slow.clone()]);
        check(&mut p, &[bonus, slow.value])?;
        // 已持有的 14 通过 +50 再挂接，原位置被移除，新的位置位于仍活跃的减速之后。
        p.install_skills(&a, &[[14, 10]])?;
        check(&mut p, &[slow.value, bonus])?;
        p.runtime
            .common_skills
            .append_timed_changes(30396, 150, duration, vec![slow.clone()]);
        check(&mut p, &[slow.value, bonus, slow.value])?;
        p.update(duration + 50, &Default::default(), None)?;
        check(&mut p, &[bonus, slow.value])?;
        p.update(duration + 150, &Default::default(), None)?;
        check(&mut p, &[bonus])?;
        p.runtime.common_skills.append_timed_changes(
            30396,
            duration + 200,
            duration,
            vec![slow.clone()],
        );
        p.install_skills(&a, &[])?;
        check(&mut p, &[slow.value])?;
        p.install_skills(&a, &[[14, 10]])?;
        check(&mut p, &[slow.value, bonus])?;
        p.clear_object_effects()?;
        check(&mut p, &[bonus])?;
    }
    Ok(())
}

/// 75F3C0 两段分别取 S0 和 S2、S1。复用同一动作验证跨目标归零及杀手之王三件的严格边界。
#[test]
fn monk_sidewind_chronicle_contacts() -> Result<()> {
    use crate::combat::{character_hit::HitCharacter, hit_receive::HitCallback};
    let a = archive()?;
    let rules = crate::character::equipment::EquipmentRules::load(&a)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let damage = crate::combat::damage::DamageRules::load(&a)?;
    for (count, limit) in [(2, 170), (3, 224)] {
        let gear = rules.test_gear(&a, &catalog, 4, &[420634, 410634, 400634][..count])?;
        for (face, sign) in [(Direction::Right, 1), (Direction::Left, -1)] {
            for remote in [false, true] {
                let mut p = actor(&a, 0, 10, remote)?;
                gear.install_modifiers(&mut p.skill_environment.modifier);
                p.runtime.resources.facing = face;
                for phase in [0, 1] {
                    enter(&mut p, 77, phase)?;
                    let cases = if phase == 0 {
                        [(201, -1), (200, 0), (-201, 0), (0, 0), (201, -1)]
                    } else {
                        [(limit + 1, 1), (limit, 2), (100, 0), (101, 2), (-225, 0)]
                    };
                    for (distance, expected) in cases {
                        let x = p.runtime.position()[0] + sign * distance;
                        let bounds =
                            crate::collision::CollisionBox::from_bounds([x, 230, 25, 5, 5, 5]);
                        p.body_hit_callback(
                            HitCallback::Attacker,
                            [1, 7],
                            [x, 230, 0],
                            bounds,
                            false,
                            None,
                            false,
                        )?;
                        assert_eq!(p.runtime.resources.motions.attack.knuck_back, expected);
                    }
                }
                // 用相同横距经过 13 受击主回调，检查 4C2032 的第六项确实传到了目标。
                let mut t = actor(&a, 0, 10, false)?;
                t.runtime.network_identity = Some([1, 7]);
                let x = p.runtime.position()[0] + sign * 180;
                t.runtime.physics.axes[0].position = x as f32;
                let packet = dnf_protocol::peer::HitPacket {
                    attacker: OWNER,
                    target: [1, 7],
                    contact_x_bits: (x as f32).to_bits(),
                    contact_remaining: [230, 25, 5, 5, 5],
                    stuck: false,
                    random_seed: 123,
                };
                let hit = crate::combat::character_hit::receive_initial_character_hit(
                    &packet, &mut p, &mut t, &damage,
                )?;
                assert!(hit.received);
                let request = t.runtime.pending_request().context("没有站立受击请求")?;
                assert_eq!(
                    request.arguments.get(5),
                    Some(&if count == 3 { 2 } else { 1 })
                );
            }
        }
    }
    Ok(())
}
