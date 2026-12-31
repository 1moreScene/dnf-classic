//! 同版脚本的角色实例、伤害链、附加次序和对等通知，不依赖真人组队。
#[path = "tests/fountain_test.rs"]
mod fountain;
#[path = "tests/fountain_hp_test.rs"]
mod fountain_hp;
use super::*;
use crate::{
    character::equipment::EquipmentRules,
    jobs::player::PlayerCharacter,
    skill::{SkillDataSource, SkillModification},
};
use dnf_protocol::peer::{SkillEffectPacket, StationaryObjectPacket};
use dnf_pvf::{character::Document, equipment::Catalog};

/// 从原 PVF 注册技能与动作，控制席和旁观席都用同样的受体资料。
fn actor(a: &Archive, id: u16, controlling: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [300., 300., 0.], 0, 0, 60, 1)?;
    p.runtime.network_identity = Some([0x111, id]);
    p.objects
        .install_scene([0x111, id], !controlling, [].into());
    p.install_skills(a, &[[20, 1], [21, 1], [22, 1], [23, 1]])?;
    load(a, &mut p.runtime)?;
    p.runtime.controlling = controlling;
    p.runtime.hp.value = 1000;
    p.runtime.damage.clock = || 0;
    Ok(p)
}

/// 仅本地 50325 的同版资料允许通过验证。
fn archive() -> Result<Archive> {
    crate::test_archive()
}

/// 参数在施放者端产生，转交受体时不回读其技能与装备。
fn take(p: &mut PlayerCharacter, id: i32) -> Result<Protection> {
    Protection::from_skill(&p.runtime, &mut p.skill_environment.modifier, id)
}

/// 共用附加时钟，模拟游戏更新后移交粒子和物件。
fn step(p: &mut PlayerCharacter, now: i32) -> Result<()> {
    p.runtime.resources.now_ms = now;
    p.runtime
        .advance_protection(&mut p.objects, &mut p.particles)
}

/// 5DD8D0 的上限、施法者保底和双身份。重复转移不得再次扣生命。
#[test]
fn priest_protection_emblem_peer_limits() -> Result<()> {
    let a = archive()?;
    let mut caster = actor(&a, 11, true)?;
    let mut victim = actor(&a, 12, true)?;
    let mut remote = actor(&a, 12, false)?;
    let attack = AttackInfo::default();
    let gift = take(&mut caster, EMBLEM)?;
    gift.clone().apply(&mut caster.runtime, 0)?;
    assert_eq!(caster.runtime.distributed_damage(&attack, 100)?, 100);
    gift.clone().apply(&mut victim.runtime, 0)?;
    gift.apply(&mut remote.runtime, 0)?;
    assert_eq!(
        victim
            .runtime
            .common_skills
            .protection_visuals(true)
            .count(),
        1
    );
    assert_eq!(
        victim
            .runtime
            .common_skills
            .protection_visuals(false)
            .count(),
        4
    );
    caster.runtime.hp.value = 12;
    victim
        .runtime
        .sync_protection_sources(&[caster.runtime.protection_source().unwrap()])?;
    assert_eq!(
        victim
            .runtime
            .apply_damage_from(&attack, 100, Some([3, 4]))?,
        89
    );
    let msg = victim
        .runtime
        .take_protection_notifications()
        .pop()
        .unwrap();
    let packet = SkillEffectPacket::<21>::decode_body(&msg.body)?;
    assert_eq!(packet.identity, [0x111, 11]);
    assert_eq!(packet.skill, 20);
    assert_eq!(
        remote.receive_protection_event(&mut caster, &msg.body, |_| None)?,
        Some(true)
    );
    assert_eq!(caster.runtime.hp.value, 1);
    for actor in [&caster, &remote] {
        let layers = actor
            .runtime
            .common_skills
            .protection_visuals(false)
            .map(|v| v.path)
            .collect::<Vec<_>>();
        assert!(layers.iter().any(|v| v.ends_with("/guard2.ani")));
        assert!(!layers.iter().any(|v| v.ends_with("/guard1.ani")));
    }
    assert_eq!(
        remote.receive_protection_event(&mut caster, &msg.body, |_| None)?,
        Some(false)
    );
    assert_eq!(victim.runtime.distributed_damage(&attack, 1000)?, 1000);
    caster.runtime.hp.value = 1000;
    victim
        .runtime
        .sync_protection_sources(&[caster.runtime.protection_source().unwrap()])?;
    assert_eq!(
        victim.runtime.distributed_damage(&attack, 1000)?,
        1000 - (280 - 11)
    );
    assert!(!victim.runtime.common_skills.has_buff_category(0x26));
    Ok(())
}

/// 5DCD20 同类模式替换、物魔差别、最后一击完整防御和来源退出状态 52。
#[test]
fn priest_protection_shields_and_break_notification() -> Result<()> {
    let a = archive()?;
    let mut caster = actor(&a, 11, true)?;
    let mut t = actor(&a, 12, true)?;
    let mut remote = actor(&a, 12, false)?;
    let physical = AttackInfo {
        absolute_damage: 500,
        ..Default::default()
    };
    let magic = AttackInfo {
        attack_type: 1,
        ..physical.clone()
    };
    let gift = take(&mut caster, LIGHT)?;
    gift.clone().apply(&mut t.runtime, 0)?;
    gift.apply(&mut remote.runtime, 0)?;
    assert!(t.runtime.absorbs_hit(&physical));
    assert!(!t.runtime.absorbs_hit(&magic));
    let mut response = DefenseResponse {
        kind: 0,
        damage_percent: 100,
    };
    t.runtime.protection_defense(&physical, &mut response);
    assert_eq!((response.kind, response.damage_percent), (1, 0));
    t.runtime
        .consume_shield(&physical, 247, MovementDirection::Left)?;
    assert!(t.runtime.absorbs_hit(&physical));
    t.runtime
        .consume_shield(&physical, 999, MovementDirection::Right)?;
    assert!(!t.runtime.absorbs_hit(&physical));
    let msg = t.runtime.take_protection_notifications().pop().unwrap();
    assert_eq!(
        SkillEffectPacket::<4>::decode_body(&msg.body)?.data,
        [12, 0, 17, 1]
    );
    assert_eq!(
        remote.receive_protection_event(&mut caster, &msg.body, |_| None)?,
        Some(true)
    );
    assert!(!remote.runtime.absorbs_hit(&physical));
    step(&mut t, 1)?;
    Protection::heal_wind(&caster.runtime, 2000, 100).apply(&mut t.runtime, 2)?;
    assert!(t.runtime.absorbs_hit(&magic));
    caster.runtime.action.state =
        CharacterState::for_job(crate::jobs::priest::PriestState::HealWind);
    t.runtime
        .sync_protection_sources(&[caster.runtime.protection_source().unwrap()])?;
    assert!(t.runtime.absorbs_hit(&physical));
    caster.runtime.action.state = CharacterState::Standing;
    t.runtime
        .sync_protection_sources(&[caster.runtime.protection_source().unwrap()])?;
    assert!(!t.runtime.absorbs_hit(&physical));
    Ok(())
}

/// 5DD030 在受体资源初始化时只写前三帧。重启、定位与整段赋值不应串到另一个时钟。
#[test]
fn priest_protection_shield_flip_frames() -> Result<()> {
    let a = archive()?;
    let mut caster = actor(&a, 11, true)?;
    for (gift, suffix) in [
        (take(&mut caster, LIGHT)?, "divinelight/appear.ani"),
        (
            Protection::heal_wind(&caster.runtime, 2000, 100),
            "healwind/buffappear.ani",
        ),
    ] {
        let mut peer = actor(&a, 12, false)?;
        gift.apply(&mut peer.runtime, 0)?;
        let original = &peer
            .runtime
            .common_skills
            .protection_visuals(false)
            .find(|v| v.path.ends_with(suffix))
            .context("缺少护盾出现动画")?
            .animation;
        let mut clock = original.clone();
        for n in 0..8 {
            clock.setCurrentFrame(n)?;
            assert_eq!(clock.current_flip_type(), (n < 3).then_some(3));
        }
        clock.restart(1000)?;
        clock.advance(1000)?;
        assert_eq!(clock.current_flip_type(), Some(3));
        clock.set_flip_type(1);
        assert_eq!(clock.current_flip_type(), Some(1));
        assert_eq!(original.current_flip_type(), Some(3));
    }
    Ok(())
}

/// 5DE020 不吞掉合法的一点生命，首次致死才在状态 4 的恢复阶段启用保护。
#[test]
fn priest_protection_fountain_recovers_once() -> Result<()> {
    let a = archive()?;
    let mut t = actor(&a, 11, true)?;
    let gift = take(&mut t, FOUNTAIN)?;
    let Kind::Fountain(_, f) = gift.effect else {
        unreachable!()
    };
    gift.apply(&mut t.runtime, 0)?;
    assert_eq!(t.runtime.fountain_aura(), Some((350, [10, 10, 20])));
    t.runtime.request_hp(1, false)?;
    t.runtime.request_hp(9, false)?;
    assert_eq!(t.runtime.hp.value, 9);
    t.runtime.request_hp(-1000, false)?;
    t.runtime.request_hp(550, false)?;
    assert_eq!(t.runtime.hp.value, 1);
    step(&mut t, 1)?;
    let state = t.runtime.queue.pending.take().unwrap();
    assert_eq!(state.state, CharacterState::Damage);
    assert_eq!(state.arguments, [4, 0, 1, 400, 400]);
    t.runtime.action.state = CharacterState::Damage;
    step(&mut t, 9)?;
    t.runtime.action.damage_phase = DamagePhase::Recovery;
    step(&mut t, 10)?;
    assert!(t.runtime.protected());
    step(&mut t, 1010)?;
    step(&mut t, 2009)?;
    assert_eq!(t.runtime.hp.value, 1);
    // 5AEC8E 是正恢复首次交付时的实际受体倍率，与施放者的 S4 体力修正彼此独立。
    t.runtime.regeneration_scene.hp_scale = 1.5;
    step(&mut t, 2010)?;
    assert_eq!(t.runtime.hp.value, 1 + f.restore * 3 / 2);
    assert!(!t.runtime.fountain_protected());
    assert!(t.runtime.fountain_aura().is_none());
    t.runtime.request_hp(0, true)?;
    assert_eq!(t.runtime.hp.value, 0);
    Ok(())
}

/// 5E0480 物理不反击，主动间隔不抑制魔法反击。15h 必须同时匹配 24012、速度和感电四项。
#[test]
fn priest_protection_lightning_warning_peer() -> Result<()> {
    let a = archive()?;
    let mut caster = actor(&a, 11, true)?;
    let mut owner = actor(&a, 12, true)?;
    let mut remote = actor(&a, 12, false)?;
    let gift = take(&mut caster, REVENGE)?;
    gift.clone().apply(&mut owner.runtime, 0)?;
    gift.apply(&mut remote.runtime, 0)?;
    owner
        .runtime
        .counter_lightning(&AttackInfo::default(), [300, 280, 7], 0)?;
    step(&mut owner, 1)?;
    assert!(owner.objects.instances.is_empty());
    owner.runtime.roll_lightning(true, [300, 280, 7], 0)?;
    owner.runtime.roll_lightning(true, [301, 280, 7], 0)?;
    owner.runtime.roll_lightning(false, [302, 280, 7], 0)?;
    step(&mut owner, 2)?;
    assert_eq!(
        owner
            .objects
            .instances
            .iter()
            .filter(|o| o.definition.index == 48012)
            .count(),
        2
    );
    let mut out = Vec::new();
    owner.objects.publish_creations(1, &mut out)?;
    let p = StationaryObjectPacket::<41>::decode_body(&out[0].body)?;
    assert_eq!(p.owner, Some([0x111, 12]));
    assert_eq!(&p.data[0..2], &24012u16.to_le_bytes());
    let mut bad = p.clone();
    bad.data[25] ^= 1;
    assert!(!remote.receive_revenge_warning(bad, 1)?);
    assert!(remote.receive_revenge_warning(p.clone(), 1)?);
    assert!(!remote.receive_revenge_warning(p, 1)?);
    let second = StationaryObjectPacket::<41>::decode_body(&out[1].body)?;
    assert!(remote.receive_revenge_warning(second, 1)?);
    owner
        .objects
        .advance(1500, owner.runtime.position(), true)?;
    let mut children = 0;
    for message in owner.objects.take_messages() {
        if let Ok(child) = dnf_protocol::peer::WarningChild::decode(&message.body) {
            assert!(remote.receive_source_warning_child(&child, 1500)?);
            assert!(!remote.receive_source_warning_child(&child, 1500)?);
            children += 1;
        }
    }
    assert_eq!(children, 2);
    let incoming = remote
        .objects
        .instances
        .iter()
        .find(|o| o.definition.index == 24012 && o.position()[0] == 302)
        .unwrap();
    let attack = incoming.attack.as_ref().unwrap();
    let shock = attack.active_status.iter().find(|s| s.level == 25).unwrap();
    assert_eq!((shock.probability, shock.duration), (10., 5000));
    assert!(
        owner
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 24012)
    );
    Ok(())
}

/// 五类武器、职业默认武器、摆放与受体换装均不能覆写已经产生的等级和装备参数。
#[test]
fn priest_protection_weapons_and_equalization() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 11, true)?;
    let mut t = actor(&a, 12, true)?;
    let (_, doc) = Document::for_job(&a, 4)?;
    let default = EquipmentRules::load(&a)?.collect(&a, &Catalog::load_runtime(&a)?, 4, &[])?;
    p.skill_environment.modifier.slots[9]
        .equipment
        .push(SkillModification {
            job: 4,
            skill: 22,
            index: 1,
            operation: 0,
            amount: 37,
            source: SkillDataSource::LevelInfo,
            mode: 3,
        });
    let snapshot = take(&mut p, LIGHT)?;
    p.skill_environment.modifier.slots[9].equipment.clear();
    for kind in (0..5).chain([default.weapon_index()?]) {
        p.change_weapon(&a, &doc, kind)?;
        t.change_weapon(&a, &doc, kind)?;
        for placed in [false, true] {
            p.runtime.resources.motions.setCarryWeapon(!placed);
            t.runtime.resources.motions.setCarryWeapon(!placed);
            snapshot.clone().apply(&mut t.runtime, 0)?;
            assert_eq!(
                t.runtime
                    .common_skills
                    .protection(|c| c.shield.as_ref())
                    .unwrap()
                    .effect
                    .capacity,
                285
            );
            let Kind::Shield(s) = take(&mut p, LIGHT)?.effect else {
                unreachable!()
            };
            assert_eq!(s.capacity, 248);
            for id in [EMBLEM, FOUNTAIN, REVENGE] {
                take(&mut p, id)?.apply(&mut t.runtime, 0)?;
            }
            assert!(t.runtime.has_revenge());
            assert!(t.runtime.fountain_aura().is_some());
            assert!(t.runtime.common_skills.has_buff_category(0x26));
        }
    }
    t.runtime.common_skills.disenchant();
    assert!(!t.runtime.has_revenge());
    assert!(!t.runtime.absorbs_hit(&AttackInfo::default()));
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    p.install_pvp_skills(&a, &table, &[])?;
    p.runtime.attributes.pvp = Some(table.row(60));
    p.runtime.resources.statuses.mode = 4;
    t.runtime.level = 48;
    t.runtime.attributes.pvp = Some(table.row(48));
    let expected = truncate_i32(f64::from(1240. * table.row(60)[1]) / f64::from(table.row(48)[1]));
    take(&mut p, REVENGE)?.apply(&mut t.runtime, 100)?;
    assert_eq!(
        t.runtime
            .common_skills
            .changes()
            .find(|v| v.kind == 32)
            .unwrap()
            .value,
        expected as f32
    );
    Ok(())
}

/// 13h 实际受击回调在 STUCK 时不消费，破盾的一击保留零实扣，下一击再回到普通 HP 流程。
#[test]
fn priest_protection_real_hit_and_transfer() -> Result<()> {
    use crate::{
        character::StateRequest,
        combat::{character_hit::receive_attack_hit, damage::DamageRules},
    };
    use dnf_protocol::peer::HitPacket;
    let a = archive()?;
    let rules = DamageRules::load(&a)?;
    let mut caster = actor(&a, 11, true)?;
    let mut t = actor(&a, 12, true)?;
    let mut attacker = PlayerCharacter::load_initial(&a, [270., 300., 0.], 0, 0)?;
    attacker.runtime.network_identity = Some([0x111, 13]);
    attacker.receive_state(&StateRequest {
        state: CharacterState::NormalAttack,
        arguments: vec![0],
        priority: 0,
        sent: true,
    })?;
    let attack = AttackInfo {
        absolute_damage: 500,
        weapon_damage_apply: false,
        damage_reaction: 1,
        ..Default::default()
    };
    attacker.runtime.resources.install_attack(Some(&attack));
    t.runtime.attributes.set_base("[hp max]", 5000)?;
    t.runtime.assign_hp(5000, true);
    take(&mut caster, LIGHT)?.apply(&mut t.runtime, 0)?;
    let mut hit = HitPacket {
        attacker: [0x111, 13],
        target: [0x111, 12],
        contact_x_bits: 300f32.to_bits(),
        contact_remaining: [300, 0, 10, 10, 10],
        stuck: true,
        random_seed: 1,
    };
    let stuck = receive_attack_hit(&hit, &mut attacker, &mut t, &rules, None)?;
    assert!(stuck.received && stuck.report.is_none());
    assert!(t.runtime.absorbs_hit(&attack));
    hit.stuck = false;
    let blocked = receive_attack_hit(&hit, &mut attacker, &mut t, &rules, None)?
        .report
        .unwrap();
    assert_eq!((blocked.applied, blocked.hp), (0, 5000));
    assert!(!t.runtime.absorbs_hit(&attack));
    take(&mut caster, EMBLEM)?.apply(&mut t.runtime, 1)?;
    let before = caster.runtime.hp.value;
    let report = receive_attack_hit(&hit, &mut attacker, &mut t, &rules, None)?
        .report
        .unwrap();
    assert!(report.applied > 0);
    PlayerCharacter::sync_priest_protection(&mut [&mut caster, &mut t], |_| None)?;
    let paid = before - caster.runtime.hp.value;
    assert!(paid > 0);
    PlayerCharacter::sync_priest_protection(&mut [&mut caster, &mut t], |_| None)?;
    assert_eq!(caster.runtime.hp.value, before - paid);
    Ok(())
}

/// 同类以受体替换，个人附加过图留存。死亡只清理 +40 会调 +64(0) 的生命源泉。
#[test]
fn priest_protection_room_death_and_replace() -> Result<()> {
    let a = archive()?;
    let mut first = actor(&a, 11, true)?;
    let mut second = actor(&a, 12, true)?;
    let mut target = actor(&a, 13, true)?;
    assert!(!target.ai_skill_on(LIGHT));
    for id in [EMBLEM, FOUNTAIN, LIGHT, REVENGE] {
        take(&mut first, id)?.apply(&mut target.runtime, 0)?;
        // 75BE4B 查 +4 受体。第一份异源 26h 徽章已经满足，不要求 48h。
        assert!(target.ai_skill_on(LIGHT));
        assert!(!target.ai_skill_on(EMBLEM));
        assert!(!first.ai_skill_on(LIGHT));
    }
    take(&mut second, EMBLEM)?.apply(&mut target.runtime, 1)?;
    target.runtime.resources.now_ms = 2;
    target.runtime.resources.outputs.clear();
    target.runtime.common_skills.leave_room();
    crate::jobs::common::advance(
            &mut target.runtime, &mut target.skill_environment, &mut target.usage, &mut target.effects,
            &mut target.objects, &mut target.particles, &Default::default(),
        )?;
    assert!(
        target
            .runtime
            .resources
            .outputs
            .iter()
            .any(|action| matches!(action, ActionOutput::StatusLoop(tag,9) if tag=="DL_MOVE_LOOP"))
    );
    let source = target
        .runtime
        .common_skills
        .protection(|s| s.emblem.as_ref())
        .unwrap();
    assert_eq!(source.source, second.runtime.network_identity);
    let before = first.runtime.hp.value;
    assert!(
        target
            .runtime
            .distributed_damage(&AttackInfo::default(), 100)?
            < 100
    );
    PlayerCharacter::sync_priest_protection(&mut [&mut first, &mut second, &mut target], |_| None)?;
    assert_eq!(first.runtime.hp.value, before);
    assert!(second.runtime.hp.value < before);
    assert!(target.runtime.fountain_aura().is_some());
    target.runtime.hp.dead = true;
    target.runtime.resources.now_ms = 3;
    crate::jobs::common::advance(
            &mut target.runtime, &mut target.skill_environment, &mut target.usage, &mut target.effects,
            &mut target.objects, &mut target.particles, &Default::default(),
        )?;
    target.runtime.hp.dead = false;
    assert!(target.runtime.fountain_aura().is_none());
    assert!(target.runtime.absorbs_hit(&AttackInfo::default()));
    assert!(target.runtime.has_revenge());
    assert!(target.runtime.common_skills.has_buff_category(0x26));
    target.runtime.sync_protection_sources(&[])?;
    assert!(!target.runtime.absorbs_hit(&AttackInfo::default()));
    target.runtime.common_skills.clear();
    assert!(!target.ai_skill_on(LIGHT));
    assert!(!target.runtime.absorbs_hit(&AttackInfo::default()));
    assert!(!target.runtime.has_revenge());
    assert_eq!(
        target
            .runtime
            .common_skills
            .protection_visuals(false)
            .count(),
        0
    );
    Ok(())
}

/// 14h 的实扣差额开始远端天使等待，0Ch 到来直接结束。旁观席不申请状态、不重复回送 HP。
#[test]
fn priest_protection_fountain_remote_hp() -> Result<()> {
    use dnf_protocol::peer::{HpDamagePacket, HpPacket};
    let a = archive()?;
    let mut first = actor(&a, 11, true)?;
    let mut target = actor(&a, 12, false)?;
    let mut report = HpDamagePacket {
        attacker: [3, 4],
        target: [0x111, 12],
        contact_x_bits: 0,
        contact_remaining: [0; 5],
        damage: 999,
        applied: 999,
        hp: 1,
        critical: false,
        additional: 0,
        response: 0,
    };
    take(&mut first, FOUNTAIN)?.apply(&mut target.runtime, 0)?;
    target.runtime.record_damage_report(report.clone())?;
    assert!(target.runtime.common_skills.changes().any(|s| s.kind == 14));
    report.damage = 1000;
    report.applied = 0;
    target.runtime.record_damage_report(report)?;
    assert!(!target.runtime.common_skills.changes().any(|s| s.kind == 14));
    target.runtime.assign_hp(1, true);
    step(&mut target, 1)?;
    assert!(target.runtime.queue.pending.is_none());
    target.runtime.action.state = CharacterState::Damage;
    step(&mut target, 2)?;
    target.runtime.action.damage_phase = DamagePhase::Recovery;
    step(&mut target, 3)?;
    assert!(target.runtime.fountain_protected());
    target.runtime.receive_hp(&HpPacket {
        identity: [0x111, 12],
        requested: 181,
        decrease: 0,
    })?;
    assert_eq!(target.runtime.hp.value, 181);
    assert!(!target.runtime.fountain_protected());
    assert!(target.runtime.fountain_aura().is_none());
    step(&mut target, 2500)?;
    assert_eq!(target.runtime.hp.value, 181);
    Ok(())
}

/// 5DF314 重置同一份连续发射器，不能每帧往场景遗留一份持续发射的生成器。
#[test]
fn priest_protection_fountain_particle_lifetime() -> Result<()> {
    let a = archive()?;
    let mut t = actor(&a, 11, true)?;
    take(&mut t, FOUNTAIN)?.apply(&mut t.runtime, 0)?;
    let mut peak = 0;
    for now in (0..10000).step_by(20) {
        step(&mut t, now)?;
        t.particles.advance_instances(&mut t.objects, now)?;
        assert_eq!(t.particles.generator_count(), 0);
        peak = peak.max(t.particles.particles.len());
    }
    // 每趟两只天使，800 毫秒寿命。最多同时保留当前帧和之前四十帧。
    assert!(peak > 0 && peak <= 82, "粒子峰值 {peak}");
    t.runtime.common_skills.disenchant();
    step(&mut t, 10000)?;
    t.particles.advance_instances(&mut t.objects, 10900)?;
    assert!(t.particles.particles.is_empty());
    assert_eq!(t.particles.generator_count(), 0);
    Ok(())
}

/// 944608 由命中通知还原同一初始种子。受击者和攻击者分别取两个索引，各自控制对应的 48012。
#[test]
fn priest_protection_two_sided_hit() -> Result<()> {
    use crate::{
        character::StateRequest,
        combat::{
            character_hit::receive_attack_hit, damage::DamageRules, hit_receive::hit_receive_seed,
        },
        random::room_random,
    };
    use dnf_protocol::peer::HitPacket;
    let a = archive()?;
    let rules = DamageRules::load(&a)?;
    let mut caster = actor(&a, 11, true)?;
    let mut victim = actor(&a, 12, true)?;
    let mut attacker = PlayerCharacter::load_initial(&a, [270., 300., 0.], 0, 0)?;
    attacker.runtime.network_identity = Some([0x111, 13]);
    attacker.runtime.controlling = true;
    attacker
        .objects
        .install_scene([0x111, 13], false, [].into());
    attacker.receive_state(&StateRequest {
        state: CharacterState::NormalAttack,
        arguments: vec![0],
        priority: 0,
        sent: true,
    })?;
    let attack = AttackInfo {
        absolute_damage: 30,
        weapon_damage_apply: false,
        damage_reaction: 1,
        attack_type: 1,
        ..Default::default()
    };
    attacker.runtime.resources.install_attack(Some(&attack));
    let gift = take(&mut caster, REVENGE)?;
    gift.clone().apply(&mut attacker.runtime, 0)?;
    gift.apply(&mut victim.runtime, 0)?;
    let sk = &caster.runtime.skills.skills[&REVENGE];
    let mut hit = HitPacket {
        attacker: [0x111, 13],
        target: [0x111, 12],
        contact_x_bits: 300f32.to_bits(),
        contact_remaining: [300, 0, 10, 10, 10],
        stuck: true,
        random_seed: 0,
    };
    // 从原 S2、S3 选择能同时通过两条概率门的同一份 13h。
    for i in 0..=u16::MAX {
        hit.random_seed = i;
        let seed = hit_receive_seed(&hit) as u32;
        if (0..=1).all(|n| {
            room_random(seed, 0x18ca6a + n, 1000) < sk.static_data(2 + n as i32, None) as u32
        }) {
            break;
        }
    }
    assert!(receive_attack_hit(&hit, &mut attacker, &mut victim, &rules, None)?.received);
    for player in [&mut attacker, &mut victim] {
        step(player, 1)?;
        assert!(player.objects.instances.is_empty());
    }
    hit.stuck = false;
    let left = attacker.runtime.position();
    let right = victim.runtime.position();
    assert!(receive_attack_hit(&hit, &mut attacker, &mut victim, &rules, None)?.received);
    for (player, expected) in [(&mut attacker, right), (&mut victim, left)] {
        step(player, 2)?;
        let warnings = player
            .objects
            .instances
            .iter()
            .filter(|o| o.definition.index == 48012)
            .map(|o| o.position()[0])
            .collect::<Vec<_>>();
        assert_eq!(warnings, [expected[0]]);
    }
    assert!(caster.objects.instances.is_empty());
    Ok(())
}
