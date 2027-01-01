//! 实际角色安装、重算和解除通知 9 的强化，核对公共能力与上限生命周期。
use anyhow::Result;
use dnf_game::{character::equipment_effects::StatusProjection, jobs::player::PlayerCharacter};
use dnf_pvf::{Archive, power::PowerRules};

/// 本人按比例调整当前 HP、MP，非控制端只改变上限并等待同步。强化变化不覆盖其他场景来源。
#[test]
fn power_up_party() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let rules = PowerRules::load(&a)?;
    assert_eq!(
        rules.values["[power up bonus]"],
        [250, 300, 7200, 300, 7200, 200, 200, 200, 4500, 5000]
    );
    let (_, doc) = dnf_pvf::character::Document::for_job(&a, 4)?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for (controlling, battle) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut p = PlayerCharacter::load_job(&a, 4, [300., 300., 0.], 0, 0, 60, 1)?;
        p.runtime.network_identity = Some([0x111, 10000]);
        p.install_skills(&a, &[])?;
        if battle {
            p.install_pvp_skills(&a, &table, &[])?;
            p.runtime.attributes = dnf_game::character::attributes::CharacterAttributes::from_pvp(
                &doc, 60, 1, None, &table,
            )?;
            p.on_attributes_changed(true, false)?;
            p.enter_pvp(&a)?;
        }
        p.runtime.controlling = controlling;
        let mut projection = StatusProjection::default();
        let initial = p.runtime.attributes.clone();
        let (hp, mp) = (initial.integer("[hp max]")?, initial.integer("[mp max]")?);
        p.runtime.hp.value = hp / 2;
        p.usage.mp.value = mp / 3;
        assert!(projection.sync_power_up(&mut p, Some(&rules))?);
        assert!(!projection.sync_power_up(&mut p, Some(&rules))?);
        let boosted = &p.runtime.attributes;
        for name in ["[physical attack]", "[magical attack]"] {
            assert_eq!(boosted.get(name)?.base, initial.get(name)?.base + 300);
        }
        for i in 0..2 {
            assert_eq!(
                boosted.equipment_defense[i].base,
                initial.equipment_defense[i].base + 7200
            );
        }
        for name in ["[attack speed]", "[cast speed]", "[move speed]"] {
            assert!(
                (boosted.get(name)?.multiplier - initial.get(name)?.multiplier - 0.2).abs() < 1e-6
            );
        }
        let hp2 = boosted.integer("[hp max]")?;
        let mp2 = boosted.integer("[mp max]")?;
        assert_eq!(
            boosted.get("[hp max]")?.base - initial.get("[hp max]")?.base,
            (4500. * initial.scaling(2)) as i32
        );
        assert_eq!(
            boosted.get("[mp max]")?.base - initial.get("[mp max]")?.base,
            5000
        );
        assert!(hp2 > hp && mp2 > mp);
        if controlling {
            assert!(
                (p.runtime.hp.value as f32 - hp2 as f32 * (hp / 2) as f32 / hp as f32).abs() <= 1.
            );
            assert!(
                (p.usage.mp.value as f32 - mp2 as f32 * (mp / 3) as f32 / mp as f32).abs() <= 1.
            );
        } else {
            assert_eq!((p.runtime.hp.value, p.usage.mp.value), (hp / 2, mp / 3));
        }
        projection.sync_training(&mut p.runtime.attributes, [8, 0, 0])?;
        assert!(projection.sync_power_up(&mut p, None)?);
        assert!(!projection.sync_power_up(&mut p, None)?);
        assert_eq!(
            p.runtime.attributes.get("[physical attack]")?.base,
            initial.get("[physical attack]")?.base + 8
        );
        projection.sync_training(&mut p.runtime.attributes, [0; 3])?;
        for tag in [
            "[hp max]",
            "[mp max]",
            "[physical attack]",
            "[magical attack]",
            "[attack speed]",
            "[move speed]",
            "[cast speed]",
        ] {
            assert_eq!(p.runtime.attributes.integer(tag)?, initial.integer(tag)?);
        }
    }
    Ok(())
}

/// 八类胜方增益按实际 power.etc 的等级列写入，重复通知不叠加，替换时不残留前一种。
#[test]
fn power_up_winner_random_buff() -> Result<()> {
    use dnf_protocol::guild::power::RandomBuff;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let rules = PowerRules::load(&a)?;
    let mut p = PlayerCharacter::load_job(&a, 4, [300., 300., 0.], 0, 0, 60, 1)?;
    p.install_skills(&a, &[])?;
    let mut projection = StatusProjection::default();
    let before = p.runtime.attributes.clone();
    for kind in 0..8 {
        for grade in 1..=4 {
            let source = Some((&rules, RandomBuff { kind, grade }));
            assert!(projection.sync_random_buff(&mut p, source)?);
            assert!(!projection.sync_random_buff(&mut p, source)?);
            let a = &p.runtime.attributes;
            let value = rules.random_buffs[kind as usize].amounts[grade as usize - 1];
            let add = |n| if kind == n { value } else { 0. };
            assert!(
                (a.cool_time_multiplier - before.cool_time_multiplier - add(0) * 0.01).abs() < 1e-6
            );
            for tag in ["[physical attack]", "[magical attack]"] {
                assert_eq!(a.get(tag)?.base, before.get(tag)?.base + add(1) as i32);
            }
            for i in 0..2 {
                assert_eq!(a.critical_hit[i], before.critical_hit[i] + add(2));
            }
            for tag in ["[attack speed]", "[cast speed]", "[move speed]"] {
                assert!(
                    (a.get(tag)?.multiplier - before.get(tag)?.multiplier - add(3) * 0.001).abs()
                        < 1e-6
                );
            }
            for i in 0..4 {
                assert_eq!(
                    a.elemental_damage[i].base,
                    before.elemental_damage[i].base + add(4) as i32
                );
                let tag = dnf_pvf::character::ATTRIBUTE_TAGS[6 + i];
                assert_eq!(a.get(tag)?.base, before.get(tag)?.base + add(6) as i32);
            }
            assert!((a.hit_rate - before.hit_rate - add(5) * 0.1).abs() < 1e-6);
            assert!((a.stuck_on_attack - before.stuck_on_attack + add(5) * 0.1).abs() < 1e-6);
            for (tag, n) in [
                ("[stuck resistance]", 5),
                ("[poison resistance]", 7),
                ("[stun resistance]", 7),
            ] {
                assert_eq!(a.get(tag)?.base, before.get(tag)?.base + add(n) as i32);
            }
        }
    }
    assert!(projection.sync_random_buff(&mut p, None)?);
    assert!(!projection.sync_random_buff(&mut p, None)?);
    assert_eq!(
        p.runtime.attributes.get("[poison resistance]")?.base,
        before.get("[poison resistance]")?.base
    );
    Ok(())
}
