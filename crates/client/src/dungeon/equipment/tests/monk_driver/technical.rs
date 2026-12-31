//! 以同一席位、同一穿戴、未学习技巧精通时的原始移动属性作为对照，核对入场后的实际动作速度。
use super::*;
use dnf_game::character::attributes::AttributeValue;
use dnf_protocol::{player::PlayerData, skill::SkillInfo};

/// 5B0470 对速度项按千分之一增加倍率，保留单精度写回边界，再核对实际运动控制器的输入。
fn speed(actor: &ActiveCharacter, base: AttributeValue, level: i32) -> Result<()> {
    driver_speed(actor, base, level, None)
}

/// 离手时 13 的个人加速、14 的常驻移速和镰刀场地分开计入，回收只保留常驻行。
pub(super) fn driver_speed(
    actor: &ActiveCharacter,
    mut base: AttributeValue,
    level: i32,
    field: Option<f32>,
) -> Result<()> {
    let player = &actor.player;
    let r = &player.runtime;
    let skill = r.skills.skills.get(&14);
    assert_eq!(skill.map_or(0, |s| s.level), level);
    let mut add_speed = |value: f32| {
        base.multiplier += value * 0.001;
    };
    if !r.resources.motions.isCarryWeapon() {
        add_speed(
            r.skills.skills[&13].static_data(1, Some(&mut &player.skill_environment.modifier))
                as f32,
        );
    }
    if level > 0 {
        let value =
            skill
                .unwrap()
                .level_data(0, level, Some(&mut &player.skill_environment.modifier));
        add_speed(value as f32);
    }
    if let Some(amount) = field {
        add_speed(amount);
    }
    let expected = base.integer().max(1);
    assert_eq!(
        r.resources.attributes.movement_speed, expected,
        "身份 {:?} 控制席 {} 等级 {level}",
        r.network_identity, r.controlling
    );
    assert_eq!(r.attributes.action_speed("[move speed]")?, expected);
    assert_eq!(
        r.attributes.get("[move speed]")?.multiplier,
        base.multiplier
    );
    Ok(())
}

/// 复用实际入场的职业、觉醒、武器和技能，避免把测试中的武器倍率当作能力基值。
pub(super) fn loadout(a: &Assets, weapon: u32, level: u8) -> Result<(Character, CharacterDetails)> {
    let (mut c, mut d) = priest_common::priest(a, 9, weapon, 13)?;
    c.growth = 0x12;
    let (_, doc) = dnf_pvf::character::Document::for_job(&a.pvf, 4)?;
    d.stats = CharacterStats::new(AttributeRecord::for_level(&doc, 60, 2)?.wire(100))?;
    if level > 0 {
        d.skills.push([14, level]);
    }
    Ok((c, d))
}

/// 洛兰本人与队友分别从自己的详细信息进入首房，第二次进场及重复刷新不能遗漏或累加。
#[test]
fn technical_party_entry() -> Result<()> {
    let mut a = monk_apparition::assets()?;
    for weapon in [0, 35001, 35300, 35600, 35900, 36200] {
        let (c, d) = loadout(&a, weapon, 0)?;
        let reference = ActiveCharacter::from_assets(&mut a, &c, &d, false, 0)?;
        let base = reference.player.runtime.attributes.get("[move speed]")?;
        let [(mut room, mut own), (peer, _)] = monk_apparition::pair(&mut a, weapon, &[[14, 10]])?;
        speed(&own, base, 10)?;
        speed(&peer.others[0].active, base, 10)?;
        let ally_speed = room.others[0]
            .active
            .player
            .runtime
            .resources
            .attributes
            .movement_speed;
        for now in [200, 300] {
            crate::dungeon::party::spawn(room.entry.room().unwrap(), &mut own, now)?;
            speed(&own, base, 10)?;
            room.update_auras(&mut own, &a.pvf, now)?;
            speed(&own, base, 10)?;
            assert_eq!(
                room.others[0]
                    .active
                    .player
                    .runtime
                    .resources
                    .attributes
                    .movement_speed,
                ally_speed
            );
        }
    }
    Ok(())
}

/// 双方分别作为本机进入同一真实决斗场。两条路径均须安装决斗场技能表并在清理后保留被动。
#[test]
fn technical_pvp_entry() -> Result<()> {
    use crate::dungeon::pvp::team_render::setup_players;
    use dnf_protocol::pvp::{EMPTY, OPEN};
    let mut a = monk_apparition::assets()?;
    let maps = MapCatalog::load(&a.pvf)?;
    let mut seats = [(EMPTY, OPEN); 8];
    seats[0] = (21, 2);
    seats[1] = (11, 1);
    let mut base = None;
    for (local, level) in [(11, 0), (11, 10), (21, 10)] {
        let mut skills = vec![[13, 1]];
        if level > 0 {
            skills.push([14, level]);
        }
        let (room, own, _) =
            setup_players(&mut a, seats, &maps, 50025, local, Some((11, 4, 2, skills)))?;
        let actor = if local == 11 {
            &own
        } else {
            &room.others[0].active
        };
        assert_eq!(actor.player.skill_environment.modifier.mode, 4);
        let initial = *base.get_or_insert(actor.player.runtime.attributes.get("[move speed]")?);
        speed(actor, initial, level.into())?;
    }
    Ok(())
}

/// 在副本中应用实际 SKILL_INFO 和换装路径，投影须撤销旧等级，不能重算队友或复制已装行。
#[test]
fn technical_skill_and_weapon() -> Result<()> {
    let mut a = monk_apparition::assets()?;
    let [(mut room, mut own), _] = monk_apparition::pair(&mut a, 0, &[])?;
    let base = own.player.runtime.attributes.get("[move speed]")?;
    let (role, details) = loadout(&a, 0, 0)?;
    let data = PlayerData {
        actor_id: Some(9),
        details: vec![details],
        ..Default::default()
    };
    let mut now = 100;
    for level in [2, 6, 0, 4] {
        let mut info = SkillInfo {
            skills: vec![[0, 13, 1]],
            ..Default::default()
        };
        if level > 0 {
            info.skills.push([1, 14, level]);
        }
        own.install_skill_info(&a.pvf, &info, &role, &data, true)?;
        now += 100;
        room.update_auras(&mut own, &a.pvf, now)?;
        speed(&own, base, level.into())?;
    }
    own.player.equipment_skill_level("priest", 14, 2);
    now += 100;
    room.update_auras(&mut own, &a.pvf, now)?;
    speed(&own, base, 6)?;
    own.player
        .receive_state(&dnf_game::character::StateRequest {
            state: dnf_game::character::state::CharacterState::Standing,
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
    now += 100;
    room.update_auras(&mut own, &a.pvf, now)?;
    speed(&own, base, 4)?;
    for weapon in [35001, 35300, 35600, 35900, 36200, 0] {
        let (c, d) = loadout(&a, weapon, 0)?;
        let reference = ActiveCharacter::from_assets(&mut a, &c, &d, false, now)?;
        let (c, d) = loadout(&a, weapon, 4)?;
        own.install_details(&a.pvf, &c, &d, true)?;
        now += 100;
        room.update_auras(&mut own, &a.pvf, now)?;
        speed(
            &own,
            reference.player.runtime.attributes.get("[move speed]")?,
            4,
        )?;
    }
    Ok(())
}

/// 56617 的上衣选项 24 对应技巧精通；装备等级增量由实际 EQU 资料解析。
pub(super) fn coat() -> dnf_protocol::player::EquippedItem {
    dnf_protocol::player::EquippedItem {
        slot: 3,
        id: 56617,
        durability: 24,
        look: 56617,
        additional: 0,
        attribute: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    }
}

/// A087F3 读组 3 的 +230，4B7081 的城镇步行只读 +388。分别核对显示文本、原始倍率与最终移速。
fn panel(
    actor: &ActiveCharacter,
    mut initial: AttributeValue,
    level: i32,
    walk: f32,
) -> Result<()> {
    speed(actor, initial, level)?;
    let p = &actor.player;
    if level > 0 {
        let value = p.runtime.skills.skills[&14].level_data(
            0,
            level,
            Some(&mut &p.skill_environment.modifier),
        );
        initial.multiplier += value as f32 * 0.001;
    }
    let percent = (f64::from(initial.multiplier) - 1.) * 100.;
    assert_eq!(actor.status().personal_number(14)?, percent);
    assert_eq!(
        actor.status().personal_value(14)?,
        Some(format!("{percent:+.1}%"))
    );
    assert_eq!(actor.town_speed(), walk);
    Ok(())
}

/// 城镇登录、学习、加级、卸下和回城都核对实际面板；同一角色换场景不重复累加。
#[test]
fn edge_monk_town() -> Result<()> {
    let mut a = monk_apparition::assets()?;
    for weapon in [0, 35001, 35300, 35600, 35900, 36200] {
        let (mut c, d) = loadout(&a, weapon, 0)?;
        let mut data = PlayerData {
            actor_id: Some(d.actor_id),
            details: vec![d],
            skill_info: Some(SkillInfo {
                skills: vec![[0, 13, 1]],
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut own = ActiveCharacter::enter_session(&mut a, &mut c, &data, 0)?;
        let base = own.player.runtime.attributes.get("[move speed]")?;
        let walk = own.town_speed();
        panel(&own, base, 0, walk)?;
        // 不同于换装触发的防具精通重算，单独的技能通知也须立即更新面板。
        for level in [1, 4, 0, 4] {
            let mut info = SkillInfo {
                skills: vec![[0, 13, 1]],
                ..Default::default()
            };
            if level > 0 {
                info.skills.push([1, 14, level]);
            }
            own.install_skill_info(&a.pvf, &info, &c, &data, false)?;
            panel(&own, base, i32::from(level), walk)?;
            data.skill_info = Some(info);
        }
        let (_, mut worn) = loadout(&a, weapon, 4)?;
        let mut fresh = ActiveCharacter::from_assets(&mut a, &c, &worn, false, 100)?;
        panel(&fresh, base, 4, walk)?;
        worn.equipment.push(coat());
        // 4242C1 本人使用新技能表。即使穿脱通知附带较早的技能等级，也只采用其中的新装备。
        let mut older = worn.clone();
        older.skills.iter_mut().find(|v| v[0] == 14).unwrap()[1] = 3;
        assert!(data.receive(dnf_protocol::USERINFO, &older.body()?)?);
        own.install_details(&a.pvf, &c, data.local_details().unwrap(), false)?;
        panel(&own, base, 5, walk)?;
        fresh.install_details(&a.pvf, &c, &worn, false)?;
        panel(&fresh, base, 5, walk)?;
        fresh.enter_equipment(43, 200)?;
        panel(&fresh, base, 5, walk)?;
        data.details[0] = worn.clone();
        let mut returning = ActiveCharacter::enter_session(&mut a, &mut c, &data, 300)?;
        panel(&returning, base, 5, walk)?;
        worn.equipment.pop();
        returning.install_details(&a.pvf, &c, &worn, false)?;
        panel(&returning, base, 4, walk)?;
        fresh.install_details(&a.pvf, &c, &worn, true)?;
        panel(&fresh, base, 4, walk)?;
        fresh.enter_equipment(43, 400)?;
        panel(&fresh, base, 4, walk)?;
        // 旧详情仍列出 14，晚到的空技能通知负责撤回其附加。
        data.skill_info.as_mut().unwrap().skills.pop();
        let stale = ActiveCharacter::enter_session(&mut a, &mut c, &data, 500)?;
        panel(&stale, base, 0, walk)?;
    }
    Ok(())
}

/// 副本双方装卸上衣后立即检查，再经场景扫描复核。不能滞后一帧或把个人能力投给队友。
#[test]
fn edge_monk_avatar() -> Result<()> {
    let mut a = monk_apparition::assets()?;
    let [(mut room, mut own), (mut peer, mut ally)] = monk_apparition::pair(&mut a, 0, &[[14, 4]])?;
    let (c, mut d) = loadout(&a, 0, 0)?;
    let reference = ActiveCharacter::from_assets(&mut a, &c, &d, false, 0)?;
    let base = reference.player.runtime.attributes.get("[move speed]")?;
    let walk = reference.town_speed();
    let other = ally.status().personal_number(14)?;
    panel(&own, base, 4, walk)?;
    d.skills.push([14, 4]);
    for (now, level) in [(400, 5), (600, 4)] {
        if level == 5 {
            d.equipment.push(coat());
        } else {
            d.equipment.pop();
        }
        for target in [&mut own, &mut peer.others[0].active] {
            target.install_details(&a.pvf, &c, &d, true)?;
            panel(target, base, level, walk)?;
        }
        room.update_auras(&mut own, &a.pvf, now)?;
        peer.update_auras(&mut ally, &a.pvf, now)?;
        panel(&own, base, level, walk)?;
        panel(&peer.others[0].active, base, level, walk)?;
        assert_eq!(ally.status().personal_number(14)?, other);
    }
    Ok(())
}
