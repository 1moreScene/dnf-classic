/// 对照 4E6EC1、4E238A 与 94427E 核对被动重算、投掷出手、复制和一次性加成。
#[test]
fn common_skill_passives_and_throw() -> Result<()> {
    use crate::character::{casting::Casting, equipment::EquipmentBonuses};
    use dnf_protocol::{avatar::Cell, peer::*};
    let a = crate::test_archive()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let cell = Cell { slot: 3, id: 6001 };
    let item = catalog.1.stackables[&cell.id]
        .projectile
        .as_deref()
        .context("missing disk")?;
    let mut p = PlayerCharacter::load_initial(&a, [300., 200., 0.], 0, 0)?;
    let mut copy = PlayerCharacter::load_initial(&a, [300., 200., 0.], 0, 0)?;
    for player in [&mut p, &mut copy] {
        player.runtime.level = 60;
        player.runtime.network_identity = Some([0x111, 10000]);
        player.install_skills(
            &a,
            &[
                [171, 1],
                [177, 1],
                [178, 1],
                [186, 1],
                [188, 1],
                [189, 1],
                [200, 1],
            ],
        )?;
    }
    p.runtime.controlling = true;
    p.skill_environment.controlling = true;
    copy.runtime.controlling = false;
    copy.objects.remote = true;
    let mut bonuses = EquipmentBonuses::default();
    assert!(bonuses.refresh_mastery(&mut p)?);
    assert!(!bonuses.refresh_mastery(&mut p)?);
    let stats = &mut p.runtime.attributes;
    let old = stats.critical_hit;
    let power = stats.integer("[physical attack]")?;
    bonuses.apply(stats)?;
    assert_eq!(stats.critical_hit, old.map(|n| n + 1.));
    assert_eq!(stats.back_critical_hit, [1.5; 2]);
    assert_eq!(stats.integer("[physical attack]")?, power + 4);
    p.runtime.action.state = CharacterState::NormalAttack;
    assert!(!p.can_throw_item());
    p.runtime.common_skills.cancel_requested = true;
    assert!(p.can_throw_item());
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: cell.slot,
            id: cell.id,
            additional: 1,
            ..Default::default()
        });
    assert!(p.prepare_throw(&a, cell, item)?);
    p.apply_local_notifications()?;
    assert!(p.release_throw().is_none());
    p.runtime.resources.now_ms = 70;
    Casting::update(&mut p.runtime);
    p.apply_local_notifications()?;
    p.runtime.resources.motions.advance(400)?;
    assert_eq!(p.release_throw(), Some(cell));
    assert!(p.release_throw().is_none());
    let before = p.usage.mp.value;
    p.use_throw(&a, item, 0, 400, false)?;
    assert!(p.usage.mp.value < before);
    let messages = p.objects.take_messages();
    let create = messages
        .iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .context("missing throw")?;
    let increase = messages
        .iter()
        .find(|m| m.opcode == THROW_MASTERY)
        .context("missing mastery")?;
    let bonus = ThrowMasteryPacket::decode_body(&increase.body)?;
    assert_eq!(bonus.bonus, 10);
    assert!(!copy.receive_throw(&a, &create.body, 0, 400)?);
    copy.use_throw(&a, item, 0, 400, true)?;
    assert!(copy.receive_throw(&a, &create.body, 0, 400)?);
    assert!(copy.receive_throw_bonus(bonus)?);
    assert!(!copy.receive_throw_bonus(bonus)?);
    assert_eq!(
        p.objects.instances[0].attack.as_ref().unwrap().damage_bonus,
        copy.objects.instances[0]
            .attack
            .as_ref()
            .unwrap()
            .damage_bonus
    );
    Ok(())
}
