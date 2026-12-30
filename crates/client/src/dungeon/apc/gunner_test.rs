//! 同一束卫星射线的 13h 到达 APC 管理席时，显示可以仍停在预警。
use super::*;
use dnf_game::character::{StateRequest, state::CharacterState};

/// 由角色的原施法入口生成 15h，观察席仍按技能等级和所属席核对创建参数。
fn launcher(pvf: &dnf_pvf::Archive, local: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 2, [300., 300., 0.], 0, 0, 60, 2)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.runtime.controlling = local;
    p.objects.install_scene([0x111, 11], !local, [].into());
    p.install_skills(pvf, &[[54, 1]])?;
    p.update(0, &Default::default(), None)?;
    p.runtime.damage.clock = || 0;
    let s = &p.runtime.skills.skills[&54];
    let cast = vec![0, 0, 54, s.static_data(0, None), s.static_data(1, None), 1, 3, 3];
    for arguments in [cast, vec![1]] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(p)
}

/// APC 受击只按有效的控制席通知结算，不因两次收包之间未走动画丢失持续伤害。
#[test]
fn gunner_launcher_satellite_apc_batch() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let rules = DamageRules::load(&assets.pvf)?;
    let mut caster = launcher(&assets.pvf, true)?;
    let mut peer = launcher(&assets.pvf, false)?;
    let mut wire = vec![];
    caster.objects.publish_creations(0, &mut wire)?;
    assert!(peer.receive_satellite(&wire[0].body, 0)?);
    let beam = &peer.objects.instances[0];
    let initial = beam.attack.as_ref().unwrap().damage;
    let mut victim = enhanced_test::mami(&assets, beam.position(), false)?;
    let mut p = HitPacket {
        attacker: beam.local_identity(),
        target: victim.identity(),
        contact_x_bits: 300f32.to_bits(),
        contact_remaining: [300, 60, 12, 8, 10],
        stuck: false,
        random_seed: 9,
    };
    let target = &mut victim.player;
    target.runtime.controlling = true;
    target.runtime.attributes.set_base("[hp max]", 100000)?;
    target.runtime.assign_hp(100000, true);
    target.update(0, &Default::default(), None)?;
    let mut effects = vec![];
    let mut last = None;
    let mut stuck = -1;
    for round in 0..2 {
        let hp = target.runtime.hp.value;
        for expected in [1, 0] {
            let before = target.runtime.hp.value;
            let hits = contacts(None, &mut peer, target, &rules, &mut last, &mut stuck,
                None, Some(&p), 0, &mut effects)?;
            assert_eq!(hits.len(), expected, "round={round}");
            assert_eq!(target.runtime.hp.value < before, expected == 1);
        }
        assert!(target.runtime.hp.value < hp);
        assert!(!peer.objects.instances[0].attack_enabled);
        p.random_seed += 1;
    }
    assert_ne!(peer.objects.instances[0].attack.as_ref().unwrap().damage, initial);
    Ok(())
}
