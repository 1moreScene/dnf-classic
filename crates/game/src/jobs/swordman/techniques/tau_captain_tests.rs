//! 5A96A0 的实际穿戴、控制角色、满印通知和远端鬼印珠。
use super::*;
use crate::character::equipment::EquipmentRules;
use crate::character::skill_use::SkillUseNotification;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, PassiveObjectPacket};
use dnf_protocol::player::EquippedItem;
use dnf_pvf::equipment::Catalog;

/// 使用 4E9D52 遍历的真实装备位置，外观替身不影响实例编号。
fn equipped(id: u32, durability: u8, look: u32) -> EquippedItem {
    EquippedItem {
        slot: 9,
        id,
        additional: 0,
        attribute: 0,
        durability: durability.into(),
        look,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    }
}

/// 945C54 的第一项和第二项分别是技能号和等级，后面的指令标志不参与装备判定。
fn used(skill: u8, run_skill_hooks: bool) -> SkillUseNotification {
    SkillUseNotification {
        skill,
        level: 1,
        remaining_mp: 0,
        run_skill_hooks,
    }
}

/// 穿戴、破损、卸下和仅替换外观，验证 50、58 与无关技能以及达到上限的本地消息。
#[test]
fn tau_captain_horn_skill_use() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let mut p = PlayerCharacter::load_job(&pvf, 0, [300., 180., 0.], 0, 0, 60, 4)?;
    p.install_skills(&pvf, &[[47, 5], [50, 1], [58, 1], [20, 1]])?;
    for (items, skill, expected) in [
        (vec![equipped(27675, 1, 27111)], 50, 0),
        (vec![equipped(27111, 1, 27675)], 20, 0),
        (vec![equipped(27111, 1, 27675)], 50, 1),
        (vec![equipped(27111, 0, 0)], 58, 2),
        (vec![], 50, 2),
    ] {
        rules
            .collect(&pvf, &catalog, 0, &items)?
            .install_modifiers(&mut p.skill_environment.modifier);
        p.receive_skill_use(&used(skill, skill == 50))?;
        assert_eq!(p.runtime.common_skills.wave_mark_count(), expected);
        assert!(!p.runtime.common_skills.active(47));
    }
    rules
        .collect(&pvf, &catalog, 0, &[equipped(27111, 1, 0)])?
        .install_modifiers(&mut p.skill_environment.modifier);
    for _ in 0..3 {
        p.receive_skill_use(&used(58, false))?;
    }
    assert_eq!(p.runtime.common_skills.wave_mark_count(), 5);
    assert!(p.runtime.resources.local_notices.is_empty());
    p.receive_skill_use(&used(50, false))?;
    assert_eq!(p.runtime.resources.local_notices, [(16, 0xdf1, 0xff9bc8e6)]);
    p.runtime.resources.local_notices.clear();
    // 5CADE2 满印开启生成器之后每 100 毫秒重试，直到有空位前都不重复提示。
    let slot = p
        .runtime
        .skill_input
        .entries
        .iter()
        .position(|v| *v == Some(47))
        .context("missing wave mark shortcut")?;
    // 56A810 扩展栏的物理键从 6 开始，角色保存槽号从 216 开始。
    let shortcut = 6;
    p.runtime
        .skill_input
        .entries
        .swap(usize::from(dnf_protocol::skill::QUICK_SLOTS[shortcut]), slot);
    let mut device = crate::input::BindingInputContext::default();
    for now in (10..=2000).step_by(10) {
        let bindings = &mut p.skill_environment.bindings;
        device.primary.set_key(bindings.shortcuts[shortcut], now == 10);
        let held = bindings.sample(&mut device, &mut p.runtime, true);
        p.update(now, &held, None)?;
        p.apply_local_notifications()?;
        if now == 10 {
            assert_eq!(p.runtime.casting.map(|s| s.skill), Some(47));
        }
    }
    assert!(p.runtime.common_skills.active(47));
    assert_eq!(p.runtime.common_skills.wave_mark_count(), 5);
    assert!(p.runtime.resources.local_notices.is_empty());
    p.runtime.controlling = false;
    p.receive_skill_use(&used(58, false))?;
    assert!(p.runtime.resources.local_notices.is_empty());
    Ok(())
}

/// 5CB130 只在控制端追加装备产生的印。远端无印仍能重放状态 38，按 15 验证实际消耗。
#[test]
fn tau_captain_horn_bead_peer() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let equipment =
        EquipmentRules::load(&pvf)?.collect(&pvf, &catalog, 0, &[equipped(27111, 1, 0)])?;
    let actor = |local| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&pvf, 0, [300., 180., 0.], 0, 0, 60, 4)?;
        p.install_skills(&pvf, &[[2, 1], [47, 5], [50, 1], [58, 1]])?;
        p.runtime.network_identity = Some([0x111, 22]);
        p.runtime.controlling = local;
        p.objects.remote = !local;
        equipment.install_modifiers(&mut p.skill_environment.modifier);
        let slots = &mut p.runtime.skill_input.entries;
        let at = slots
            .iter()
            .position(|v| *v == Some(2))
            .context("missing shortcut")?;
        slots.swap(0, at);
        p.receive_skill_use(&used(50, false))?;
        p.receive_skill_use(&used(58, true))?;
        Ok(p)
    };
    let (mut owner, mut peer) = (actor(true)?, actor(false)?);
    assert_eq!(owner.runtime.common_skills.wave_mark_count(), 2);
    assert_eq!(peer.runtime.common_skills.wave_mark_count(), 0);
    let mut device = crate::input::BindingInputContext::default();
    let mut seen = 0;
    for now in (10..=1500).step_by(10) {
        let b = &mut owner.skill_environment.bindings;
        device.primary.set_key(b.shortcuts[0], now == 10);
        let held = b.sample(&mut device, &mut owner.runtime, true);
        owner.update(now, &held, None)?;
        peer.update(now, &Default::default(), None)?;
        let request = owner.runtime.pending_request().cloned();
        owner.apply_local_notifications()?;
        if let Some(request) = request {
            peer.receive_state(&request)?;
        }
        let mut messages = vec![];
        owner.objects.publish_creations(1, &mut messages)?;
        for msg in messages
            .iter()
            .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        {
            let mut packet = PassiveObjectPacket::decode_body(&msg.body)?;
            assert_eq!((packet.index, packet.motion.life), (20032, 3600));
            packet.motion.life += 1;
            assert!(!peer.receive_mastery_object(&packet.encode_body()?, 1, now)?);
            packet.motion.life -= 1;
            packet.data[2] ^= 1;
            assert!(!peer.receive_mastery_object(&packet.encode_body()?, 1, now)?);
            assert!(peer.receive_mastery_object(&msg.body, 1, now)?);
            assert!(!peer.receive_mastery_object(&msg.body, 1, now)?);
            seen += 1;
        }
    }
    assert_eq!(seen, 1);
    Ok(())
}
