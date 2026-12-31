//! 观察席比控制席早一步或晚一步收到穿戴。穿戴和发射消息都走游戏入口。
use super::*;
use crate::character::equipment::EquipmentRules;
use dnf_protocol::{
    peer::{
        CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket, SET_STATE, SetStatePacket,
    },
    player::EquippedItem,
};
use dnf_pvf::equipment::Catalog;

/// 从同一份 EQU 获取第九槽的真实子类型、原件、强化及增幅。
fn wear(
    a: &Archive,
    catalog: &Catalog,
    p: &mut PlayerCharacter,
    (id, attribute, enhance_type): (u32, u8, u8),
) -> Result<()> {
    let item = EquippedItem {
        slot: 9,
        id,
        look: id,
        durability: 1,
        attribute,
        enhance_type,
        additional: 0,
        enchant: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let worn = if id == 0 {
        &[]
    } else {
        std::slice::from_ref(&item)
    };
    let weapon = if id == 0 {
        dnf_protocol::default_weapon(4)?
    } else {
        id
    };
    let kind = catalog
        .get(weapon)?
        .parameters
        .as_ref()
        .unwrap()
        .sub_type
        .unwrap();
    let (_, chr) = Document::for_job(a, 4)?;
    p.change_weapon(a, &chr, kind.try_into()?)?;
    EquipmentRules::install_worn_weapon_data(catalog, worn, p)?;
    Ok(())
}

/// 给观察者和施法者安装同一组已学习技能，潜龙的满蓄须先经过蓄气与横扫。
fn begin(
    a: &Archive,
    catalog: &Catalog,
    control: bool,
    gear: (u32, u8, u8),
    full: bool,
) -> Result<PlayerCharacter> {
    let mut p = actor(a, control, &[[50, 2], [66, 1]])?;
    wear(a, catalog, &mut p, gear)?;
    let action = state(State::ThrowWeapon);
    receive(&mut p, action, &[0])?;
    if full {
        receive(&mut p, action, &[1])?;
        receive(&mut p, action, &[2])?;
    }
    receive(&mut p, action, &[3, if full { 100 } else { 0 }])?;
    assert!(p.can_change_equipment(9));
    Ok(p)
}

/// 投出后再次换装。观察者可能已过第 3 帧，或者换装在先、发射帧或 15h 在后。
#[test]
fn edge_throw_gear_precedes_packet() -> Result<()> {
    let a = archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    for (gear, full) in [
        ((35001, 0, 0), false),
        ((35300, 1, 0), true),
        ((35600, 2, 1), false),
        ((35900, 7, 2), true),
        ((36200, 11, 3), true),
        ((0, 0, 0), false),
    ] {
        let mut p = begin(&a, &catalog, true, gear, full)?;
        let at = p
            .runtime
            .resources
            .motions
            .getCurrentAnimation()
            .unwrap()
            .1
            .GetFrameStartTime(3)
            + 1;
        tick(&mut p, at)?;
        let mut out = vec![];
        p.objects.publish_creations(0, &mut out)?;
        let msg = out
            .iter()
            .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            .context("投出帧没有 15h")?;
        let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
        let item = p.objects.instances[0]
            .thrown_weapon()
            .context("投掷装备为空")?;
        assert_eq!(
            item.0,
            if gear.0 == 0 {
                dnf_protocol::default_weapon(4)?
            } else {
                gear.0
            }
        );
        assert_eq!((item.1, item.2), (gear.1, gear.2));
        let next = (35600, 0, 0);
        wear(&a, &catalog, &mut p, next)?;
        assert_eq!(p.objects.instances[0].thrown_weapon(), Some(item));
        for mode in 0..3 {
            let mut q = begin(&a, &catalog, false, gear, full)?;
            if mode == 0 {
                tick(&mut q, at)?;
            }
            wear(&a, &catalog, &mut q, next)?;
            if mode == 1 {
                tick(&mut q, at)?;
            }
            let accepted = q.receive_exorcist_weapon(&msg.body, 0, at)?;
            if mode == 2 {
                tick(&mut q, at)?;
            }
            tick(&mut q, at + 30)?;
            let retry = q.receive_exorcist_weapon(&msg.body, 0, at + 30)?;
            assert_eq!(
                (accepted, retry, q.objects.instances.len()),
                (true, false, 1),
                "{gear:?} 顺序 {mode}"
            );
            let o = &q.objects.instances[0];
            assert_eq!(o.network_identity(), Some(packet.identity));
            assert_eq!(o.thrown_weapon(), Some(item));
            assert!(q.pending_throw_identity().is_none());
        }
    }
    Ok(())
}

/// 同帧结束投掷和动作时，对应角色的 15h 先于站立 05h。两份通知必须真实存在。
#[test]
fn edge_long_frame() -> Result<()> {
    let a = archive()?;
    let mut p = begin(&a, &Catalog::load_runtime(&a)?, true, (35001, 0, 0), false)?;
    let mut out = vec![];
    p.update(1500, &Default::default(), None)?;
    p.apply_before_collisions(Some(&mut out))?;
    p.objects.publish_creations(0, &mut out)?;
    let mut order = vec![];
    for msg in out {
        if msg.opcode == SET_STATE {
            let packet = SetStatePacket::decode_body(&msg.body)?;
            assert_eq!([packet.network_id, packet.object_id], OWNER);
            assert_eq!(packet.state, 0);
            order.push(msg.opcode);
        } else if msg.opcode == CREATE_PASSIVE_OBJECT {
            let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
            assert_eq!(packet.owner, OWNER);
            assert_eq!(packet.index, 24014);
            order.push(msg.opcode);
        }
    }
    assert_eq!(order, [CREATE_PASSIVE_OBJECT, SET_STATE]);
    Ok(())
}

/// 从实际第 3 帧的 15h 取旧伤害并替换武器，任何一次有效穿戴都没有这组混合值。
#[test]
fn edge_throw_mixed_equipment() -> Result<()> {
    let a = archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    let start = |local| begin(&a, &catalog, local, (35001, 0, 0), true);
    let mut p = start(true)?;
    let at = p
        .runtime
        .resources
        .motions
        .getCurrentAnimation()
        .unwrap()
        .1
        .GetFrameStartTime(3)
        + 1;
    tick(&mut p, at)?;
    let mut out = vec![];
    p.objects.publish_creations(0, &mut out)?;
    let body = &out
        .iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .context("未收到巨旋风")?
        .body;
    let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(body)?;
    let mut q = start(false)?;
    q.equipment_skill_level("priest", 50, 1);
    wear(&a, &catalog, &mut q, (35600, 0, 0))?;
    assert_eq!(q.runtime.skills.skills[&50].level, 3);
    let mut mixed = packet.clone();
    mixed.data[6..10].copy_from_slice(&35600_u32.to_le_bytes());
    assert!(!q.receive_exorcist_weapon(&mixed.encode_particle()?, 0, at)?);
    assert_eq!(q.pending_throw_identity(), Some(packet.identity));
    let mut other = packet.clone();
    other.identity[1] += 1;
    assert!(!q.receive_exorcist_weapon(&other.encode_particle()?, 0, at)?);
    assert!(q.objects.instances.is_empty());
    assert!(q.receive_exorcist_weapon(body, 0, at)?);
    assert!(!q.receive_exorcist_weapon(body, 0, at)?);
    assert_eq!(q.objects.instances.len(), 1);
    assert_eq!(
        q.objects.instances[0].thrown_weapon(),
        p.objects.instances[0].thrown_weapon()
    );
    assert_eq!(
        q.objects.instances[0].attack.as_ref().unwrap().damage_bonus,
        p.objects.instances[0].attack.as_ref().unwrap().damage_bonus
    );
    Ok(())
}

/// 满蓄后按真实动作等到附层结束。利用控制者发出的 15h 分别验证身份、取消和换房。
#[test]
fn edge_cut_confirmation_and_cancel() -> Result<()> {
    use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket};
    let a = archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    let action = state(State::CuttingDarkness);
    let start = |local| -> Result<_> {
        let mut p = actor(&a, local, &[[100, 1]])?;
        wear(&a, &catalog, &mut p, (35900, 0, 0))?;
        receive(&mut p, action, &[0])?;
        Ok(p)
    };
    let change = |p: &mut PlayerCharacter| -> Result<()> {
        p.equipment_skill_level("priest", 100, 1);
        assert_eq!(p.runtime.skills.skills[&100].level, 2);
        wear(&a, &catalog, p, (35328, 0, 0))
    };
    let mut p = start(true)?;
    let limit = p.runtime.skills.skills[&100].static_data(0, None);
    receive(&mut p, action, &[1, limit])?;
    change(&mut p)?;
    let mut out = vec![];
    for now in (10..=2000).step_by(10) {
        tick(&mut p, now)?;
        p.objects.publish_creations(0, &mut out)?;
        if !out.is_empty() {
            break;
        }
    }
    let body = &out
        .iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .context("满蓄未创建剑气")?
        .body;
    let shot = StationaryObjectPacket::<0>::decode_body(body)?;
    assert_eq!(shot.index, 24033);
    assert_eq!(
        shot.parameter,
        p.runtime.skills.skills[&100].attack_percent(2, None) - 100
    );
    assert!(!p.receive_exorcist_magic(body, 0, 100)?);
    let mut q = start(false)?;
    assert!(!q.receive_exorcist_magic(body, 0, 100)?);
    receive(&mut q, action, &[1, limit - 1])?;
    assert!(!q.receive_exorcist_magic(body, 0, 100)?);
    change(&mut q)?;
    assert!(q.pending_equipment_creation().is_none() && q.objects.instances.is_empty());
    let mut q = start(false)?;
    receive(&mut q, action, &[1, limit])?;
    assert!(receive(&mut q, action, &[0]).is_err());
    assert!(receive(&mut q, action, &[1, limit]).is_err());
    for variant in 0..9 {
        let mut bad = shot.clone();
        let msg = match variant {
            0 => bad.message_with_secondary(OWNER),
            1 => bad.message_with_additional_data(&[0]),
            _ => {
                match variant {
                    2 => bad.owner = None,
                    3 => bad.owner = Some([OWNER[0], OWNER[1] + 1]),
                    4 => bad.identity[0] ^= 1,
                    5 => bad.identity[1] = u16::MAX,
                    6 => bad.direction = ObjectDirection::Left,
                    7 => bad.index = 24014,
                    _ => bad.direction = ObjectDirection::Neutral,
                }
                bad.message()
            }
        };
        assert!(!q.receive_exorcist_magic(&msg.body, 0, 100)?);
        assert!(q.pending_equipment_creation().is_none(), "{variant}");
    }
    let mut forged = shot.clone();
    forged.parameter += 1;
    assert!(!q.receive_exorcist_magic(&forged.message().body, 0, 100)?);
    assert_eq!(
        q.pending_equipment_creation(),
        Some((shot.index, shot.identity))
    );
    change(&mut q)?;
    assert!(q.objects.instances.is_empty() && q.pending_equipment_creation().is_none());
    assert!(q.receive_exorcist_magic(body, 0, 110)?);
    assert!(!q.receive_exorcist_magic(body, 0, 110)?);
    assert_eq!(q.objects.instances.len(), 1);
    for stop in 0..6 {
        let mut q = start(false)?;
        receive(&mut q, action, &[1, limit])?;
        assert!(!q.receive_exorcist_magic(body, 1, 100)?);
        assert!(q.pending_equipment_creation().is_none());
        assert!(!q.receive_exorcist_magic(body, 0, 100)?);
        assert!(!q.receive_exorcist_magic(body, 0, 101)?);
        assert_eq!(
            q.pending_equipment_creation(),
            Some((shot.index, shot.identity))
        );
        match stop {
            0 => receive(&mut q, CharacterState::Standing, &[])?,
            1 => receive(&mut q, CharacterState::Damage, &[4, 0, 0, 0, 0])?,
            2 => q.leave_room_objects(102)?,
            3 => q.runtime.controlling = true,
            4 => q.runtime.hp.dead = true,
            _ => q.runtime.network_identity = Some([OWNER[0], OWNER[1] + 1]),
        }
        change(&mut q)?;
        assert!(q.pending_equipment_creation().is_none());
        // 只有正常收招前已收到的创建能完成重验，其余中断和无效身份一律取消。
        assert_eq!(
            q.objects.instances.len(),
            usize::from(stop == 0),
            "退出路径 {stop}"
        );
        assert!(!q.receive_exorcist_magic(body, 0, 103)?);
        q.runtime.controlling = false;
        q.runtime.hp.dead = false;
        q.runtime.network_identity = Some(OWNER);
        assert!(!q.receive_exorcist_magic(body, 0, 104)?);
    }
    Ok(())
}
