//! 从角色公共入口核对枪手的武器预览、所有者、重算、追射和抓取确认。
use crate::{
    character::{StateRequest, skill_use::SkillShortcut, state::CharacterState},
    global::network::GetObjectId,
    input::BindingInputContext,
    jobs::{gunner::GunnerState, player::PlayerCharacter},
};
use anyhow::Result;
use dnf_pvf::Archive;

/// 与正式职业装载共用项目中的同一份原档。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 为两席独立创建角色和场景，允许对象本地号相同。
fn player(
    a: &Archive,
    job: u8,
    weapon: usize,
    growth: u8,
    skills: &[[u8; 2]],
    remote: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [300., 210., 0.], weapon, 0, 60, growth)?;
    let owner = [0x111, 11];
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.skill_environment.network_identity = Some(owner);
    p.skill_environment.controlling = !remote;
    p.objects.install_scene(owner, remote, [].into());
    p.install_skills(a, skills)?;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 从 05 状态接收入口提交原参数，不提前改动动作或绑定对象。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 724CB4 仅手炮可蓄力，多重爆头另按本枪种的静态列确认，反复查询不能扣费或插队。
#[test]
fn phase6_gunner_shortcut_weapons() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        for weapon in 0..5 {
            for remote in [false, true] {
                let mut p = player(&a, job, weapon, 2, &[[73, 1], [72, 1], [53, 1]], remote)?;
                let mp = p.usage.mp.value;
                let shots = p.runtime.skills.skills[&72].static_data(4 + weapon as i32, None);
                for _ in 0..2 {
                    let (mode, hold) = p.skill_shortcut(73);
                    assert_eq!(hold.is_some(), weapon == 3);
                    assert_eq!(
                        matches!(mode, SkillShortcut::Disabled),
                        remote || weapon != 3
                    );
                    assert_eq!(
                        matches!(p.skill_shortcut(72).0, SkillShortcut::Disabled),
                        remote || shots <= 0
                    );
                    assert!(!p.skill_hold(53).unwrap().active);
                }
                assert!(p.runtime.pending_request().is_none());
                assert_eq!(p.usage.mp.value, mp);
            }
        }
    }
    Ok(())
}

/// 726C34 按角色双段标识和已登记主机体查找，换所有者、换房后重新关闭 G-0。
#[test]
fn phase6_gunner_g0_registration() -> Result<()> {
    let a = archive()?;
    let mut p = player(
        &a,
        5,
        0,
        3,
        &[[79, 1], [80, 1], [81, 1], [95, 10], [96, 1]],
        false,
    )?;
    p.runtime.skill_input.entries[0] = Some(79);
    let mut keys = BindingInputContext::default();
    assert!(matches!(p.skill_shortcut(96).0, SkillShortcut::Disabled));
    for t in (20..=1700).step_by(20) {
        let b = &mut p.skill_environment.bindings;
        keys.primary.set_key(b.shortcuts[0], t == 20);
        let held = b.sample(&mut keys, &mut p.runtime, true);
        p.update(t, &held, None)?;
        p.apply_local_notifications()?;
        p.objects.advance(t, p.runtime.position(), true)?;
    }
    for (owner, disabled) in [
        ([0x111, 11], false),
        ([0x111, 12], true),
        ([0x112, 11], true),
        ([0x111, 11], false),
    ] {
        p.runtime.network_identity = Some(owner);
        assert_eq!(
            matches!(p.skill_shortcut(96).0, SkillShortcut::Disabled),
            disabled
        );
    }
    p.leave_room_objects(1701)?;
    assert!(matches!(p.skill_shortcut(96).0, SkillShortcut::Disabled));
    Ok(())
}

/// 70B370…70B50F 男、女重火器奥义与精通重新装配时分别撤销等级与耗蓝修正。
#[test]
fn phase6_gunner_mastery_reset() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let mut p = player(&a, job, 3, 2, &[[36, 1], [73, 1]], false)?;
        let base = p.runtime.skills.skills[&36].mp_cost_rate;
        let normal = p.runtime.skills.skills[&73].mp_cost_rate;
        let mut rate = None;
        for learned in [true, true, false, true, false] {
            let skills = &[[36, 1], [73, 1], [21, 1], [44, 1]];
            p.install_skills(&a, &skills[..if learned { 4 } else { 2 }])?;
            let target = &p.runtime.skills.skills[&36];
            assert_eq!(target.level, if learned { 2 } else { 1 });
            if learned {
                assert!(target.mp_cost_rate < base);
                assert_eq!(
                    target.mp_cost_rate,
                    *rate.get_or_insert(target.mp_cost_rate)
                );
            } else {
                assert_eq!(target.mp_cost_rate, base);
            }
            assert_eq!(p.runtime.skills.skills[&73].level, 1);
            assert_eq!(p.runtime.skills.skills[&73].mp_cost_rate, normal);
        }
    }
    Ok(())
}

/// 追射序号须由接收席在同一次拔枪内消费，拒收错误不能提前烧掉本次机会。
#[test]
fn phase6_gunner_volley_replay() -> Result<()> {
    let a = archive()?;
    for remote in [false, true] {
        let mut p = player(&a, 2, 0, 4, &[[69, 1]], remote)?;
        assert!(!p.receive_advanced_bullet(&[1]));
        enter(&mut p, CharacterState::NormalAttack, &[0, 0])?;
        for bad in [&[][..], &[0], &[2, 1], &[1, 1], &[u8::MAX]] {
            assert!(!p.receive_advanced_bullet(bad));
        }
        assert_eq!(p.receive_advanced_bullet(&[1]), remote);
        assert!(!p.receive_advanced_bullet(&[1]));
        enter(&mut p, CharacterState::Standing, &[])?;
        assert!(!p.receive_advanced_bullet(&[1]));
    }
    Ok(())
}

/// 20 用两段无符号标识，22 用完整 32 位对象号，错参、错席或未进入试探动作不能绑定。
#[test]
fn phase6_gunner_grab_identity() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        for remote in [false, true] {
            let mut p = player(&a, job, 0, 2, &[[4, 1], [6, 1], [14, 1]], remote)?;
            let target = [0x8211, 7];
            let packed = GetObjectId(target) as i32;
            let args = [14, i32::from(target[0]), i32::from(target[1])];
            assert_eq!(p.peer_grab_request(20, &args), Some(target));
            assert_eq!(p.peer_grab_request(22, &[0, packed]), Some(target));
            for bad in [
                &[14][..],
                &[4, 1, 2],
                &[14, -1, 7],
                &[14, 1, 65536],
                &[14, 1, 2, 3],
            ] {
                assert_eq!(p.peer_grab_request(20, bad), None);
            }
            assert_eq!(p.peer_grab_request(22, &[1, packed]), None);
            assert_eq!(p.peer_grab_request(21, &[0, packed]), None);
            assert!(!p.bind_peer_grab(target, 20));
            let knee = CharacterState::for_job(GunnerState::AerialKnee);
            enter(&mut p, knee, &[14])?;
            assert!(p.probing_grab());
            assert!(!p.bind_peer_grab(target, 22));
            assert_eq!(p.bind_peer_grab(target, 20), remote);
            if remote {
                enter(&mut p, knee, &args)?;
                assert_eq!(p.grab_target(), Some(GetObjectId(target)));
                assert!(p.held_knee_contact(target));
                assert!(!p.held_knee_contact([0x8211, 8]));
                assert!(!p.bind_peer_grab(target, 20));
            }
        }
    }
    Ok(())
}
