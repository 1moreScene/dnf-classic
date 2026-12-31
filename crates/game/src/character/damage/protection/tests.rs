//! 90cn 站立保护扩展。两份角色分别走本机碰撞和远端回报，不改变 60 版探针的默认规则。
use super::*;
use crate::{
    character::StateRequest,
    combat::{
        character_hit::receive_attack_hit, damage::DamageRules, defense_response::DefenseAppendage,
    },
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{SET_STATE, SetStatePacket};
use dnf_pvf::Archive;

/// 保持原伤害计算，只固定测试使用的角色随机时钟。
fn clock() -> u32 {
    0
}

/// 从与原版比较探针相同的职业、武器和首段普攻构造一对真实角色。
fn players(pvf: &Archive, controlled: bool) -> Result<(PlayerCharacter, PlayerCharacter)> {
    let mut source = PlayerCharacter::load_initial(pvf, [430., 234., 0.], 0, 0)?;
    let mut target = PlayerCharacter::load_initial(pvf, [474., 234., 0.], 0, 0)?;
    source.enter_pvp(pvf)?;
    target.enter_pvp(pvf)?;
    source.runtime.network_identity = Some([1, 1]);
    source.receive_state(&StateRequest {
        state: CharacterState::NormalAttack,
        arguments: vec![0],
        priority: 0,
        sent: true,
    })?;
    let r = &mut target.runtime;
    r.damage.clock = clock;
    r.network_identity = Some([1, 2]);
    r.controlling = controlled;
    r.physics.locally_controlled = controlled;
    r.attributes.set_base("[hp max]", 100)?;
    r.assign_hp(100, true);
    r.set_pvp_standing_protection(true);
    Ok((source, target))
}

/// 按 13h 协议编解码后进入主回调，实际的扣血、反应和命中暂停沿用游戏路径。
fn strike(
    source: &mut PlayerCharacter,
    target: &mut PlayerCharacter,
    rules: &DamageRules,
    stuck: bool,
) -> Result<Option<HpDamagePacket>> {
    let hit = HitPacket {
        attacker: [1, 1],
        target: [1, 2],
        contact_x_bits: 474_f32.to_bits(),
        contact_remaining: [234, 0, 10, 10, 10],
        stuck,
        random_seed: 1,
    };
    let hit = HitPacket::decode_body(&hit.encode_body())?;
    let result = receive_attack_hit(&hit, source, target, rules, None)?;
    assert!(result.received);
    Ok(result.report)
}

/// 逐击重放 13h、14h、05h。远端即使看见满额，也必须等受击者提交倒地。
#[test]
fn standing_chain_peer() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let rules = DamageRules::load(&pvf)?;
    let (mut attacker, mut local) = players(&pvf, true)?;
    let (mut origin, mut remote) = players(&pvf, false)?;
    let mut total = 0;
    while total < 25 {
        let report = strike(&mut attacker, &mut local, &rules, false)?.unwrap();
        assert!(report.applied > 0);
        assert!(strike(&mut origin, &mut remote, &rules, false)?.is_none());
        let mut packet = HpDamagePacket::decode_body(&report.message().body)?;
        packet.damage += 100;
        packet.additional += 100;
        remote.runtime.assign_hp(packet.hp, true);
        remote.runtime.record_damage_report(packet)?;
        total += report.applied;
        let progress = (f64::from(total) / 25.).min(1.);
        for actor in [&local, &remote] {
            assert_eq!(actor.runtime.pvp_standing_protection_progress()?, progress);
            assert_eq!(actor.runtime.pvp_protection_progress()?, [0., 0.]);
        }
        assert!(remote.runtime.pending_request().is_none());
        let mut out = Vec::new();
        local.apply_state_notification(Some(&mut out))?;
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].opcode, SET_STATE);
        let packet = SetStatePacket::decode_body(&out[0].body)?;
        let state = CharacterState::from_native(packet.state.into());
        if total < 25 {
            assert_eq!(state, CharacterState::Knockback);
        } else {
            assert_eq!(state, CharacterState::Damage);
            assert_eq!(packet.arguments, [4, 2, 0, 0, 0]);
            assert_eq!(remote.runtime.action.state, CharacterState::Knockback);
        }
        remote.receive_state(&StateRequest {
            state,
            arguments: packet.arguments,
            priority: 0,
            sent: true,
        })?;
        for actor in [&local, &remote] {
            assert_eq!(actor.runtime.action.state, state);
            let r = &actor.runtime;
            if total < 25 {
                assert_eq!(r.pvp_standing_protection_progress()?, progress);
            } else {
                assert_eq!(r.pvp_standing_protection_progress()?, 0.);
                assert_eq!(r.action.damage_phase, DamagePhase::Recovery);
                assert!(r.action.damage_state_marked);
                assert_eq!(r.action.down_damage_total, 0);
                assert_eq!(r.action.gravity_damage_total, report.applied);
            }
        }
    }
    Ok(())
}

/// 为精确边界只替换本次实扣，使用和命中回调相同的一次性身份及队列。
fn fixed_hit(target: &mut PlayerCharacter, applied: i32) -> Result<()> {
    let hit = HitPacket {
        attacker: [1, 1],
        target: [1, 2],
        contact_x_bits: 0,
        contact_remaining: [0; 5],
        stuck: false,
        random_seed: 1,
    };
    let r = &mut target.runtime;
    r.queue
        .addSetStatePacket(CharacterState::Knockback, vec![1, 100, 0], 3, true, false);
    r.track_standing_contact(&hit, true);
    let hp = r.hp.value - applied;
    r.assign_hp(hp, true);
    r.record_damage_report(HpDamagePacket {
        attacker: hit.attacker,
        target: hit.target,
        contact_x_bits: hit.contact_x_bits,
        contact_remaining: hit.contact_remaining,
        damage: 1000,
        applied,
        hp,
        critical: false,
        additional: 1000,
        response: 0,
    })
}

/// 首击恰好 25%、同帧多击、脱离硬直、死亡和复活都按真实状态入口重置。
#[test]
fn standing_boundary_and_reset() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let (_, mut target) = players(&pvf, true)?;
    fixed_hit(&mut target, 24)?;
    assert_eq!(
        target.runtime.pending_request().unwrap().state,
        CharacterState::Knockback
    );
    let standing = target.runtime.pvp_standing_protection_progress()?;
    assert_eq!(
        target
            .runtime
            .pvp_protection_remaining([0., 0., standing])?,
        [None, None, Some(1)]
    );
    let packet = target.runtime.damage.reports[0];
    target.runtime.record_damage_report(packet)?;
    assert_eq!(
        target.runtime.pvp_standing_protection_progress()?,
        24. / 25.
    );
    fixed_hit(&mut target, 1)?;
    assert_eq!(
        target.runtime.pending_request().unwrap().state,
        CharacterState::Damage
    );
    let standing = target.runtime.pvp_standing_protection_progress()?;
    assert_eq!(
        target
            .runtime
            .pvp_protection_remaining([0., 0., standing])?,
        [None, None, Some(0)]
    );
    target.apply_state_notification(None)?;
    target.revive(1)?;
    fixed_hit(&mut target, 24)?;
    target.apply_state_notification(None)?;
    target.update(3000, &Default::default(), None)?;
    target.apply_before_collisions(None)?;
    assert_eq!(
        target.runtime.pvp_standing_protection_progress()?,
        24. / 25.
    );
    target.apply_state_notification(None)?;
    assert_eq!(target.runtime.action.state, CharacterState::Standing);
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 0.);
    fixed_hit(&mut target, 1)?;
    target.apply_state_notification(None)?;
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 1. / 25.);
    target.runtime.assign_hp(0, true);
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 0.);
    target.revive(1)?;
    fixed_hit(&mut target, 25)?;
    assert_eq!(
        target.runtime.pending_request().unwrap().state,
        CharacterState::Damage
    );
    target.apply_state_notification(None)?;
    target.revive(1)?;
    target.runtime.set_pvp_standing_protection(false);
    fixed_hit(&mut target, 26)?;
    assert_eq!(
        target.runtime.pending_request().unwrap().state,
        CharacterState::Knockback
    );
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 0.);
    Ok(())
}

/// 同一根血槽上按实际 HP 核对相同和不同的触发点，恰好达到 20% 或 15% 仍须再扣一点。
#[test]
fn protection_marker_thresholds() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let (_, mut target) = players(&pvf, true)?;
    let r = &mut target.runtime;
    r.action.state = CharacterState::Damage;
    r.action.damage_state_marked = true;
    for (air, down, expected) in [
        (10, 5, [11, 11]),
        (14, 4, [7, 12]),
        (20, 15, [1, 1]),
        (21, 16, [0, 0]),
    ] {
        r.action.gravity_damage_total = air;
        r.action.down_damage_total = down;
        if down > 15 {
            r.action.damage_state_started_ms = r.elapsed_ms();
        }
        let [a, d] = r.pvp_protection_progress()?;
        let result = r.pvp_protection_remaining([a, d, 0.])?;
        assert_eq!(result, [Some(expected[0]), Some(expected[1]), None]);
    }
    Ok(())
}

struct Guard;
impl DefenseAppendage for Guard {
    /// 测试格挡仍然有实扣的情况。
    fn active(&self) -> bool {
        true
    }
    /// 保持本次伤害倍率，单独验证格挡响应。
    fn receive_defense(&mut self, _: u32, _: &mut i32) -> Result<i32> {
        Ok(2)
    }
}

/// 即使正常扣血，霸体、格挡和无受击反应都不能把后续一击提前推入倒地。
#[test]
fn standing_reaction_gates() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let rules = DamageRules::load(&pvf)?;
    let (mut source, mut target) = players(&pvf, true)?;
    assert!(strike(&mut source, &mut target, &rules, true)?.is_none());
    target.runtime.defense.super_armor = true;
    assert!(
        strike(&mut source, &mut target, &rules, false)?
            .unwrap()
            .applied
            > 0
    );
    target
        .runtime
        .defense
        .appendages
        .push(Some(Box::new(Guard)));
    assert!(
        strike(&mut source, &mut target, &rules, false)?
            .unwrap()
            .applied
            > 0
    );
    target.runtime.defense.appendages.clear();
    source.runtime.resources.motions.attack.damage_reaction = 0;
    assert!(
        strike(&mut source, &mut target, &rules, false)?
            .unwrap()
            .applied
            > 0
    );
    assert!(target.runtime.pending_request().is_none());
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 0.);
    source.runtime.resources.motions.attack.damage_reaction = 1;
    fixed_hit(&mut target, 24)?;
    target.apply_state_notification(None)?;
    target.runtime.physics.axes[2].position = 30.;
    strike(&mut source, &mut target, &rules, false)?;
    assert_eq!(target.runtime.pending_request().unwrap().arguments[1], 0);
    target.apply_state_notification(None)?;
    assert_eq!(target.runtime.action.damage_phase, DamagePhase::Impact);
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 0.);
    target.runtime.physics.axes[2].position = 0.;
    strike(&mut source, &mut target, &rules, false)?;
    target.apply_state_notification(None)?;
    assert_eq!(target.runtime.action.state, CharacterState::Damage);
    assert_eq!(target.runtime.pvp_standing_protection_progress()?, 0.);
    Ok(())
}
