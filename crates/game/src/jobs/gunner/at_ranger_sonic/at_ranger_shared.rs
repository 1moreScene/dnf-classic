//! 职业 5 的强制技能开关、武器时钟与旧弹命中。测试从角色自身枪械而非另造的枪读取结果。
use super::*;
use crate::{
    combat::damage::AttackerDamageProperties, input::BindingInputContext,
    jobs::player::PlayerCharacter,
};

/// 用职业 5 本人 CHR 装入本次技能和实枪，保留正式角色持有的技能与枪械实例。
fn player(a: &Archive, skills: &[[u8; 2]]) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 5, [320., 300., 0.], 0, 0, 60, 1)?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.objects.install_scene([0x111, 10000], false, [].into());
    p.install_skills(a, skills)?;
    p.update(0, &Default::default(), None)?;
    p.apply_local_notifications()?;
    Ok(p)
}

/// 用实际分配的格子互换快捷栏，不能丢掉同一角色其他技能的指令状态。
fn shortcuts(p: &mut PlayerCharacter, ids: [i32; 2]) -> Result<()> {
    let entries = &mut p.runtime.skill_input.entries;
    for (slot, id) in ids.into_iter().enumerate() {
        let source = entries
            .iter()
            .position(|v| *v == Some(id))
            .context("missing ranger skill")?;
        entries.swap(slot, source);
    }
    Ok(())
}

/// 走真实设备按键，保留公共状态提交前的两项参数。
fn key(
    p: &mut PlayerCharacter,
    input: &mut BindingInputContext,
    t: i32,
    slot: Option<usize>,
) -> Result<Option<StateRequest>> {
    let b = &mut p.skill_environment.bindings;
    for i in 0..2 {
        input.primary.set_key(b.shortcuts[i], slot == Some(i));
    }
    let held = b.sample(input, &mut p.runtime, true);
    p.update(t, &held, None)?;
    let req = p.runtime.pending_request().cloned();
    p.apply_local_notifications()?;
    Ok(req)
}

/// 11 进入连射，同一个 24 分别控制 5、20 两个键。禁用时不许借用另一个绑定。
#[test]
fn at_ranger_shared_cancel() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for learned in [0, 1] {
        for id in [5, 20] {
            let mut p = player(&a, &[[11, 1], [5, 3], [20, 1], [24, learned]])?;
            shortcuts(&mut p, [11, id])?;
            let mut input = BindingInputContext::default();
            assert_eq!(
                key(&mut p, &mut input, 1, Some(0))?
                    .context("FastShoot")?
                    .arguments,
                [0, 11]
            );
            key(&mut p, &mut input, 11, None)?;
            for s in [5, 20] {
                assert_eq!(p.runtime.skills.skills[&s].enabled_for_state, learned > 0);
            }
            let before = p.usage.counted_skill_uses;
            let q = key(&mut p, &mut input, 21, Some(1))?;
            assert_eq!(q.is_some_and(|v| v.arguments == [1, id]), learned > 0);
            assert_eq!(p.usage.counted_skill_uses - before, i32::from(learned));
        }
    }
    Ok(())
}

/// 读取已装备枪械正在使用的起手、后延迟和收招，脚本两列逐项变更。
fn clocks(p: &mut PlayerCharacter) -> [i32; 3] {
    let gun = p.gunner.as_ref().unwrap();
    let m = &mut p.skill_environment.modifier;
    [
        gun.delay(&p.runtime, m, 0),
        gun.delay(&p.runtime, m, 1),
        gun.reload_rate(&p.runtime, m),
    ]
}

/// 换装后继续使用本角色的 SD 和 ETC。只有左轮受 22 后延迟和 23 装填影响。
#[test]
fn at_ranger_shared_clock_swap() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 5)?;
    let mut p = player(&a, &[[22, 1], [23, 1]])?;
    for kind in [0, 1, 2, 3, 4, 0] {
        p.change_weapon(&a, &chr, kind)?;
        for speed in [1000, 1270] {
            p.runtime.resources.attributes.attack_speed = speed;
            for id in [22, 23] {
                p.runtime
                    .skills
                    .skills
                    .get_mut(&id)
                    .unwrap()
                    .data
                    .level_info[0][0] = 0;
            }
            let baseline = clocks(&mut p);
            p.runtime
                .skills
                .skills
                .get_mut(&22)
                .unwrap()
                .data
                .level_info[0][0] = 17;
            let delay = clocks(&mut p);
            p.runtime
                .skills
                .skills
                .get_mut(&23)
                .unwrap()
                .data
                .level_info[0][0] = 29;
            let reload = clocks(&mut p);
            assert_eq!(baseline[0], delay[0]);
            assert_eq!(baseline[2], delay[2]);
            assert_eq!(delay[..2], reload[..2]);
            if kind == 0 {
                assert!(delay[1] < baseline[1]);
                assert!(reload[2] > delay[2]);
            } else {
                assert_eq!(baseline, reload);
            }
        }
    }
    Ok(())
}

/// 60 完成后发出真实爆头弹。换装与旧弹的暴击倍率重新取样，已安装的 22 贯穿不重算。
#[test]
fn at_ranger_shared_buff_swap() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 5)?;
    for (level, bonus, power) in [(1, 21, 31), (4, 59, 86)] {
        let mut p = player(&a, &[[60, level], [5, 3], [22, 1]])?;
        let s = p.runtime.skills.skills.get_mut(&60).unwrap();
        s.data.level_info[0][level as usize - 1] = 3600;
        s.data.level_info[1][level as usize - 1] = bonus;
        p.runtime
            .skills
            .skills
            .get_mut(&22)
            .unwrap()
            .data
            .level_info[1][0] = power;
        shortcuts(&mut p, [60, 5])?;
        let mut input = BindingInputContext::default();
        assert_eq!(
            key(&mut p, &mut input, 1, Some(0))?
                .context("Death by Revolver")?
                .state,
            CharacterState::Buff
        );
        assert!(!p.runtime.common_skills.active(60));
        for t in (11..1491).step_by(10) {
            key(&mut p, &mut input, t, None)?;
        }
        assert!(p.runtime.common_skills.active(60));
        p.leave_room_objects(1500)?;
        assert!(p.runtime.common_skills.active(60));
        key(&mut p, &mut input, 1501, Some(1))?;
        for t in (1511..2801).step_by(10) {
            key(&mut p, &mut input, t, None)?;
            if !p.objects.instances.is_empty() {
                break;
            }
        }
        let original = p
            .objects
            .instances
            .first()
            .context("HeadShot")?
            .piercing_power;
        let flash = p
            .effects
            .following
            .iter()
            .find(|fx| fx.path.ends_with("reducerevolverdelayup.ani"))
            .context("missing revolver flash")?;
        assert!(flash.animation.frame.is_some());
        assert!(flash.animation.speed_percent > 0.);
        let hs = &p.runtime.skills.skills[&5];
        let expected =
            p.gunner.as_ref().unwrap().columns()[8] + power + crate::global::skill::GetLevelData(hs, 3, hs.level, None);
        assert_eq!(original, Some(expected));
        for kind in [0, 1, 2, 3, 4, 0] {
            p.change_weapon(&a, &chr, kind)?;
            let bullet = &p.objects.instances[0];
            let result = AttackerDamageProperties::from_attack_source(&p.runtime, Some(bullet))?;
            let multiplier = if kind == 0 {
                (1. + f64::from(bonus) * f64::from(0.01_f32)) as f32
            } else {
                1.
            };
            assert_eq!(result.critical_damage_multiplier, multiplier);
            assert_eq!(bullet.piercing_power, original);
        }
        for t in (2801..5501).step_by(20) {
            key(&mut p, &mut input, t, None)?;
        }
        assert!(!p.runtime.common_skills.active(60));
    }
    Ok(())
}
