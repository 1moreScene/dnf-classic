//! 从技能实际发动到 13 命中回调，分别核对普通到期与耗尽。
use super::*;
use crate::character::runtime_resources::ActionOutput;
use crate::combat::{character_hit::receive_initial_character_hit, damage::DamageRules};
use dnf_protocol::peer::HitPacket;

/// 79F04A 仅凯贾响应驱散，原鬼影步的移速和时钟保留。驱散不能播放受击耗尽声。
#[test]
fn swordman_dispel_keiga() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = soul(&a, &[84, 18])?;
    let mut dev = crate::input::BindingInputContext::default();
    let map = plain();
    for now in (10..=4100).step_by(10) {
        let b = &mut p.skill_environment.bindings;
        dev.primary.set_key(b.shortcuts[0], now == 10);
        dev.primary.set_key(b.shortcuts[1], now == 2100);
        let held = b.sample(&mut dev, &mut p.runtime, true);
        p.update(now, &held, Some(&map))?;
        p.apply_local_notifications()?;
    }
    let c = &p.runtime.common_skills;
    assert!(c.active(84) && c.active(18) && c.has_dispellable());
    assert!(p.ai_skill_on(18) && p.ai_skill_on(84));
    assert!(c.barrier.is_some());
    assert_eq!(c.status_changes(4100).count(), 0);
    p.runtime.hp.dead = true;
    p.update(4101, &Default::default(), Some(&map))?;
    p.revive(1)?;
    p.update(4102, &Default::default(), Some(&map))?;
    for path in ["/keiga/loop", "/ghoststep/stay"] {
        assert!(p.effects.animations.iter().any(|fx| fx.attached && fx.path.contains(path)), "{path}");
    }
    assert!(p.runtime.common_skills.barrier.is_some());
    p.disenchant()?;
    let c = &p.runtime.common_skills;
    assert!(c.active(18) && !c.active(84) && !c.has_dispellable());
    assert!(p.ai_skill_on(18) && !p.ai_skill_on(84));
    assert!(c.barrier.is_none());
    assert!(!c.changes().any(|v| v.kind == 27));
    assert!(c.changes().any(|v| v.kind == 11));
    p.update(4110, &Default::default(), Some(&map))?;
    assert_eq!(p.objects.effects.iter().filter(|e| e.path.contains("/keiga/disappear")).count(), 4);
    assert!(!p.runtime.resources.outputs.iter().any(|e| matches!(
        e, ActionOutput::SoundResource(tag) if tag == "TOMBSTONE_DROP"
    )));
    Ok(())
}

/// 两端接同一组状态，控制端等待正常结束，另一端接收 STUCK 与零实际扣血的攻击。
#[test]
fn soulbringer_keiga_lifetime() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = soul(&a, &[84])?;
    let mut peer = soul(&a, &[84])?;
    peer.runtime.controlling = false;
    peer.objects.remote = true;
    let mut dev = crate::input::BindingInputContext::default();
    let mut start = None;
    let map = plain();
    for now in (10..=3500).step_by(10) {
        let b = &mut p.skill_environment.bindings;
        dev.primary.set_key(b.shortcuts[0], now == 10);
        let held = b.sample(&mut dev, &mut p.runtime, true);
        p.update(now, &held, Some(&map))?;
        peer.update(now, &BTreeSet::new(), Some(&map))?;
        let request = p.runtime.pending_request().cloned();
        p.apply_local_notifications()?;
        if let Some(q) = request {
            peer.receive_state(&q)?;
        }
        if p.runtime.common_skills.active(84) {
            start.get_or_insert(now);
        }
    }
    for side in [&p, &peer] {
        let slots = side
            .effects
            .animations
            .iter()
            .filter(|fx| fx.attached && fx.path.contains("/keiga/loop"))
            .map(|fx| fx.layer)
            .collect::<Vec<_>>();
        assert_eq!(slots, [-1, -1, 1, 1]);
    }
    let skill = &p.runtime.skills.skills[&84];
    let count = skill.level_data(4, skill.level, None);
    let expiry = start.context("missing keiga")? + skill.level_data(3, skill.level, None);
    let mut source = soul(&a, &[])?;
    source.runtime.network_identity = Some([0x111, 11]);
    source.runtime.resources.motions.attack = crate::attack::AttackInfo {
        absolute_damage: 1,
        ..Default::default()
    };
    let rules = DamageRules::load(&a)?;
    let before = peer.runtime.hp.value;
    for i in 0..=count {
        let packet = HitPacket {
            attacker: [0x111, 11],
            target: [0x111, 22],
            contact_x_bits: 500f32.to_bits(),
            contact_remaining: [200, 40, 0, 0, 0],
            random_seed: 123,
            stuck: i == 0,
        };
        let hit = receive_initial_character_hit(&packet, &mut source, &mut peer, &rules)?;
        assert!(hit.received && hit.report.is_none());
        assert_eq!(hit.callbacks.len(), 6);
        assert_eq!(peer.runtime.common_skills.active(84), i < count);
        assert_eq!(peer.runtime.hp.value, before);
    }
    assert_eq!(
        peer.objects
            .effects
            .iter()
            .filter(|e| e.path.contains("/keiga/break"))
            .count(),
        4
    );
    p.update(expiry - 1, &Default::default(), Some(&map))?;
    assert!(p.runtime.common_skills.active(84));
    p.update(expiry, &Default::default(), Some(&map))?;
    assert!(!p.runtime.common_skills.active(84));
    assert_eq!(
        p.objects
            .effects
            .iter()
            .filter(|e| e.path.contains("/keiga/disappear"))
            .count(),
        4
    );
    assert!(
        p.runtime
            .resources
            .outputs
            .iter()
            .any(|e| matches!(e, ActionOutput::StopSoundGroup(15)))
    );
    assert!(
        !p.runtime
            .resources
            .outputs
            .iter()
            .any(|e| matches!(e, ActionOutput::SoundResource(tag) if tag=="TOMBSTONE_DROP"))
    );
    Ok(())
}
