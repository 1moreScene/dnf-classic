use super::*;
use crate::jobs::player::PlayerCharacter;

/// 用六份原 CHR 验证待机和休息双向切换，非待机或已死亡时不抢占主体。
#[test]
fn room_rest_all_jobs() -> Result<()> {
    let pvf = crate::test_archive()?;
    for job in 0..=5 {
        let mut player = PlayerCharacter::load_job(&pvf, job, [180., 60., 0.], 0, 0, 1, 0)?;
        player.update(32, &BTreeSet::new(), None)?;
        let actor = &mut player.runtime;
        let motion = |a: &CharacterRuntime| a.resources.motions.getCurrentAnimation().unwrap().0.action;
        assert_eq!(motion(actor), ActionMotion::Waiting, "job {job}");
        actor.action.waiting = false;
        actor.refresh_room_motion(true)?;
        assert_eq!(motion(actor), ActionMotion::Waiting);
        actor.action.waiting = true;
        actor.hp.dead = true;
        actor.refresh_room_motion(true)?;
        assert_eq!(motion(actor), ActionMotion::Waiting);
        actor.hp.dead = false;
        actor.refresh_room_motion(true)?;
        assert_eq!(motion(actor), ActionMotion::Rest, "job {job}");
        actor.refresh_room_motion(false)?;
        assert_eq!(motion(actor), ActionMotion::Waiting);
    }
    Ok(())
}
