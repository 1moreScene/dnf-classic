//! 76DF76 与 7624C4。状态时间从进入冲刺算起，初次命中不占后续计时次数。
use super::*;
use crate::{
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
