//! 76DF76 与 7624C4。状态时间从进入冲刺算起，初次命中不占后续计时次数。
use super::*;
use crate::{
    animation::{AnimationClip, CNRDAnimation},
    character::StateRequest,
    jobs::{basic::BasicJob, player::PlayerCharacter},
};
use dnf_pvf::KeyMaterial;

/// 通过角色的原状态接收入口依次进入试探、确认和冲刺，使用原 SKL 的静态列。
fn dash_actor(controlling: bool) -> Result<PlayerCharacter> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut p = PlayerCharacter::load_job(
        &a,
        BasicJob::Priest.native_code(),
        [300., 300., 0.],
        0,
        0,
        60,
        0,
    )?;
    p.runtime.network_identity = Some([0x111, 22]);
    p.runtime.controlling = controlling;
    p.objects
        .install_scene([0x111, 22], !controlling, [].into());
    p.install_skills(&a, &[[SMASHER as u8, 1]])?;
    p.update(0, &Default::default(), None)?;
    let target = (0x211 << 16) | 10002;
    for arguments in [vec![0], vec![1, target], vec![2]] {
        p.receive_state(&StateRequest {
            state: state(),
            arguments,
            priority: 4,
            sent: true,
        })?;
    }
    Ok(p)
}

/// 原始 200 毫秒、两轮。双方在 100 毫秒清一次历史，目标始终排除，重复检查不再消费。
#[test]
fn dash_history_on_both_seats() -> Result<()> {
    for control in [true, false] {
        let mut p = dash_actor(control)?;
        let s = p.smasher.as_mut().unwrap();
        let r = &mut p.runtime;
        assert_eq!((s.data[DASH_DURATION], s.data[DASH_HITS]), (200, 2));
        for (elapsed, reset) in [(99, false), (100, true), (100, false), (199, false)] {
            AddHitObject(&mut r.resources.motions.hit_history, 10003);
            r.resources.now_ms = r.resources.state_started_ms + elapsed;
            s.update(r)?;
            let seen = &r.resources.motions.hit_history.objects;
            assert!(seen.contains(&10002));
            assert_eq!(seen.contains(&10003), !reset);
        }
        assert_eq!(s.hit_timer.count(), 1);
    }
    Ok(())
}

/// 构造非整除、迟帧、仅一轮和非法除数，验证次数上限独立于动作时限。
#[test]
fn dash_remainder_and_reentry() -> Result<()> {
    let mut p = dash_actor(false)?;
    let r = &mut p.runtime;
    let s = p.smasher.as_mut().unwrap();
    s.data[DASH_HITS] = 3;
    s.begin_dash_hits(r)?;
    for (elapsed, count) in [(65, 0), (198, 1), (198, 2), (199, 2)] {
        r.resources.now_ms = r.resources.state_started_ms + elapsed;
        s.update(r)?;
        assert_eq!(s.hit_timer.count(), count);
    }
    s.data[DASH_HITS] = 1;
    s.begin_dash_hits(r)?;
    assert_eq!(s.hit_timer.count(), 0);
    assert!(s.hit_timer.isEnd());
    s.data[DASH_HITS] = 0;
    assert!(s.begin_dash_hits(r).is_err());
    Ok(())
}

/// 76DDBB 复制本帧全部受击框，受体后续换帧不改变冲刺。方向只由 4FA010 处理。
#[test]
fn dash_frame_is_local_and_copied_once() -> Result<()> {
    for facing in [MovementDirection::Right, MovementDirection::Left] {
        let mut p = dash_actor(true)?;
        p.runtime.resources.facing = facing;
        let motions = &p.runtime.resources.motions;
        let original = motions.getCurrentAnimation().unwrap().1.clip.clone();
        let mut held = original.frames[0].clone();
        held.damage_boxes = vec![[-9, -5, -1, 31, 10, 59], [4, -3, 7, 12, 6, 20]];
        let before = held.damage_boxes.clone();
        let mut target = CNRDAnimation::new(
            Arc::new(AnimationClip {
                frames: vec![held],
                looping: false,
            }),
            0,
        )?;
        assert!(target.current_frame().is_none());
        p.prepare_smasher_dash(|id| {
            assert_eq!(id, crate::global::network::GetObjectId([0x211, 10002]));
            Some((69, &mut target))
        })?;
        assert_eq!(target.current_frame().unwrap().damage_boxes, before);
        Arc::make_mut(&mut target.clip).frames[0]
            .damage_boxes
            .clear();
        p.prepare_smasher_dash(|_| panic!("冲刺中重复取帧"))?;
        let motions = &p.runtime.resources.motions;
        let clip = &motions.getCurrentAnimation().unwrap().1.clip;
        let local = [[34, -4, 20, 31, 10, 59], [47, -2, 28, 12, 6, 20]];
        assert_eq!(clip.frames[0].attack_boxes, local);
        assert_eq!(clip.frames[0].damage_boxes, original.frames[0].damage_boxes);
        assert!(original.frames[0].attack_boxes.is_empty());
        assert_eq!(clip.frames[1].attack_boxes, original.frames[1].attack_boxes);
        let right = facing == MovementDirection::Right;
        let world = crate::collision::CollisionBox::from_bounds(local[0]).in_world([0; 3], right);
        assert_eq!(world.origin[0], if right { 34. } else { -65. });
        p.receive_state(&StateRequest {
            state: state(),
            arguments: vec![3, 0],
            priority: 0,
            sent: true,
        })?;
        let (_, clock) = p.runtime.resources.motions.getCurrentAnimation().unwrap();
        assert_eq!(clock.GetCurrentFrameIndex(), Some(1));
        assert!(clock.clip.frames[0].attack_boxes.is_empty());
        assert!(
            p.runtime
                .resources
                .motions
                .current_attack_boxes()
                .is_empty()
        );
    }
    Ok(())
}

/// 空帧不能沿用旧框。注销、打断与换房均撤销本次覆盖，不改已登记的原始动作。
#[test]
fn dash_frame_cleanup_and_empty_source() -> Result<()> {
    for end in 0..4 {
        let mut p = dash_actor(false)?;
        let motions = &mut p.runtime.resources.motions;
        let (key, clock) = motions.getCurrentAnimation().unwrap();
        let mut held = clock.clip.frames[0].clone();
        let previous = vec![[2, 3, 4, 5, 6, 7]];
        motions.replace_attack_boxes(0, std::slice::from_ref(&previous))?;
        held.damage_boxes = if end == 3 {
            vec![]
        } else {
            vec![[-3, -1, 2, 6, 2, 4]]
        };
        let mut target = CNRDAnimation::new(
            Arc::new(AnimationClip {
                frames: vec![held],
                looping: false,
            }),
            0,
        )?;
        p.prepare_smasher_dash(|_| Some((160, &mut target)))?;
        let read = |p: &PlayerCharacter| {
            p.runtime
                .resources
                .motions
                .getCurrentAnimation()
                .unwrap()
                .1
                .clip
                .frames[0]
                .attack_boxes
                .clone()
        };
        if end == 3 {
            assert!(read(&p).is_empty());
        } else {
            assert_eq!(read(&p), [[40, 0, 12, 6, 2, 4]]);
        }
        match end {
            0 | 3 => p.check_grab_target(&[]),
            1 => p.receive_state(&StateRequest {
                state: CharacterState::Standing,
                arguments: vec![],
                priority: 0,
                sent: true,
            })?,
            _ => p.clear_object_effects()?,
        }
        assert!(matches!(
            p.smasher.as_ref().unwrap().dash_frame,
            DashFrame::Inactive
        ));
        p.runtime.resources.motions.setCurrentAnimation(Some(key))?;
        assert_eq!(read(&p), previous);
    }
    Ok(())
}

/// 76DD91 目标还未装入主体时继续冲刺，本段内不接受迟到的同号受体。
#[test]
fn dash_missing_animation_does_not_retry() -> Result<()> {
    let mut p = dash_actor(false)?;
    assert!(p.needs_smasher_dash_boxes());
    p.prepare_smasher_dash(|_| None)?;
    assert!(!p.needs_smasher_dash_boxes());
    p.prepare_smasher_dash(|_| panic!("本段已跳过取帧"))?;
    assert!(p.smasher_dashing());
    assert!(
        p.runtime
            .resources
            .motions
            .current_attack_boxes()
            .is_empty()
    );
    Ok(())
}
