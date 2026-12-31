use super::*;

/// 18h 的发送时钟与接收时钟奇偶相反。动画未完时换主，只有新控制席可结算一次。
#[test]
fn apc_fortune_and_weapon_circle() -> Result<()> {
    let pvf = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let mut p = PlayerCharacter::load_job(&pvf, 1, [300., 200., 0.], 0, 0, 60, 0)?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.skill_environment.network_identity = p.runtime.network_identity;
    let max = p.runtime.attributes.integer("[hp max]")?;
    for (clock, good) in [(1, true), (2, false)] {
        p.runtime.controlling = false;
        p.skill_environment.controlling = false;
        let begin = max / 2;
        p.runtime.assign_hp(begin, true);
        let mut items = QuickItems::load(&pvf, &catalog, &[[1047, 1]])?;
        let start = 13 - clock as i32;
        assert_eq!(items.use_stack(0, &mut p, start, false, clock)?, Some(1047));
        let path = if good { "common/etc/animation/fortunecoingood.ani" }
                   else { "common/etc/animation/fortunecoinbad.ani" };
        let end = start + crate::passive_object::EffectClip::load(&pvf, path)?.duration();
        items.advance(&mut p, 100, &pvf, start)?;
        items.change_master(true);
        p.runtime.controlling = true;
        p.skill_environment.controlling = true;
        items.advance(&mut p, 100, &pvf, end)?;
        assert_eq!(p.runtime.hp.value, begin);
        for tick in [end+1, end+101, end+2200] {
            items.advance(&mut p, 100, &pvf, tick)?;
        }
        let rate = if good { 0.2_f32 } else { -0.15_f32 };
        assert_eq!(p.runtime.hp.value, begin + (f64::from(max) * f64::from(rate)) as i32);
    }
    for (id, element) in [(1017, 0), (1018, 1)] {
        let mut items = QuickItems::load(&pvf, &catalog, &[[id, 1]])?;
        assert_eq!(items.input(1, &mut p, 30)?, Some(id as u32));
        let (packet, index, data) = items.circle.take().context("missing weapon circle")?;
        assert_eq!(packet.identity, p.runtime.network_identity.unwrap());
        assert_eq!((packet.item, index, data), (id as u32, 48018, [60000, element, 93]));
        assert!(items.input(1, &mut p, 31)?.is_none() && items.circle.is_none());
    }
    Ok(())
}

/// 投掷许可随控制权失效，接管中的装备键仍需等到松开后才可再次触发。
#[test]
fn ai_equipment_held_on_takeover() {
    let mut items = QuickItems::default();
    items.pending_gear = items.edge(2);
    items.change_master(true);
    assert_eq!(items.pending_gear, Some(1));
    assert_eq!(items.edge(2), None);
    items.change_master(false);
    assert_eq!(items.pending_gear, None);
    assert_eq!(items.edge(2), Some(1));
}

/// 对照比例、定量和附带睡眠的恢复。换主时只接管未交付部分。
#[test]
fn ai_stackable_recovery() -> Result<()> {
    let pvf = crate::test_archive()?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let mut p = PlayerCharacter::load_initial(&pvf, [300., 200., 0.], 0, 0)?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.skill_environment.maximum_mp = 1000;
    for (id, duration, total) in [
        (8, 1000, 300), (1085, 100, 299), (7102, 1000, 300), (1061, 1000, 150),
    ] {
        // 睡眠贝肉为 25 级睡眠，60 级使用者的持续时间经等级差换算后为零。
        p.runtime.level = if id == 1061 { 25 } else { 60 };
        for mirror in [false, true] {
            let mut items = QuickItems::load(&pvf, &catalog, &[[id, 1]])?;
            p.runtime.controlling = !mirror;
            p.skill_environment.controlling = !mirror;
            p.usage.mp.value = 0;
            p.runtime.assign_hp(1, false);
            p.runtime.clear_active_statuses(false)?;
            assert_eq!(items.commit(0, &mut p, 0)?, Some(id as u32));
            assert_eq!(
                p.runtime.has_active_status(crate::character::active_status::ActiveStatus::Sleep),
                id == 1061 && !mirror
            );
            assert!(items.commit(0, &mut p, 0)?.is_none());
            items.advance(&mut p, 0, &pvf, duration / 2)?;
            if mirror {
                assert_eq!(p.usage.mp.value, 0);
                p.runtime.controlling = true;
                p.skill_environment.controlling = true;
                items.change_master(true);
            }
            items.advance(&mut p, 0, &pvf, duration)?;
            assert_eq!(
                p.usage.mp.value,
                if mirror { total - total / 2 } else { total }
            );
            assert_eq!(p.runtime.hp.value > 1, id != 1085);
            items.advance(&mut p, 0, &pvf, duration + 1)?;
            assert_eq!(
                p.usage.mp.value,
                if mirror { total - total / 2 } else { total }
            );
        }
    }
    p.runtime.level = 60;
    let mut items = QuickItems::load(&pvf, &catalog, &[[6502, 1]])?;
    let speeds = |p: &PlayerCharacter| -> Result<_> {
        Ok([
            p.runtime.attributes.integer("[attack speed]")?,
            p.runtime.attributes.integer("[move speed]")?,
        ])
    };
    let before = speeds(&p)?;
    assert_eq!(items.commit(0, &mut p, 0)?, Some(6502));
    items.advance(&mut p, 0, &pvf, 1_799_999)?;
    let after = speeds(&p)?;
    assert!(after[0] > before[0] && after[1] > before[1]);
    items.advance(&mut p, 0, &pvf, 1_800_000)?;
    assert_eq!(before, speeds(&p)?);

    // 1082 的抗性即时生效，只有应用武器伤害的 ATK 在延迟后才会得到元素。
    for remote in [false, true] {
        p.runtime.controlling = !remote;
        let mut items = QuickItems::load(&pvf, &catalog, &[[1082, 1]])?;
        let resistance = p.runtime.attributes.integer("[dark resistance]")?;
        assert_eq!(items.commit(0, &mut p, 0)?, Some(1082));
        items.advance(&mut p, 0, &pvf, 100)?;
        assert_eq!(p.runtime.attributes.integer("[dark resistance]")?, resistance + 10);
        let effect = *p.runtime.resources.enchantments.last().unwrap();
        let mut attack = crate::attack::AttackInfo::default();
        effect.install(&mut attack, 100);
        assert!(attack.elemental_properties.is_empty());
        attack.weapon_damage_apply = true;
        effect.install(&mut attack, 100);
        assert!(attack.elemental_properties.contains(&2));
        assert!(effect.color(59_999).is_some());
        assert!(effect.color(60_000).is_none());
        p.runtime.resources.advance_enchantments(60_000);
        items.advance(&mut p, 0, &pvf, 60_000)?;
        assert_eq!(p.runtime.attributes.integer("[dark resistance]")?, resistance);
    }
    Ok(())
}
