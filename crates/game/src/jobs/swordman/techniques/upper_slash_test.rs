//! 同一普攻动作中的职业子状态、确认和暂停恢复。
use super::*;

/// 状态八不能确认二十八。换段前一帧的命中停顿不能回拨新主体及缓存。
#[test]
fn upper_slash_acknowledgement_and_pause() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let original = Action::for_job(State::NormalAttackSkill);
    let args = SwordmanAttackState::UpperSlash.arguments(2);
    for kind in [ShortSword, Katana, Blunt, LightSword, GreatSword] {
        let mut p = player(&a, kind, 7)?;
        p.update(0, &Default::default(), None)?;
        let sound = p.runtime.action.attack_sound.clone();
        assert!(
            p.runtime
                .queue
                .addSetStatePacket(original, args.clone(), 1, true, false)
        );
        p.runtime.queue.mark_sent();
        enter(&mut p, Action::NormalAttack, &[0])?;
        assert_eq!(p.runtime.queue.getSendState(), Some(original));
        enter(&mut p, original, &args)?;
        assert!(p.runtime.queue.pending.is_none());
        assert_eq!(p.runtime.action.state, Action::NormalAttack);
        assert_eq!(p.attack_state_code(), p.z_skill());
        assert_eq!(p.runtime.action.attack_sound, sound);
        assert_eq!(p.runtime.resources.motions.object_damage_type(), Some(1));
        p.runtime.pause_for_hit(100)?;
        p.update(40, &Default::default(), None)?;
        assert!(p.runtime.hit_pause.is_some());
        enter(&mut p, original, &args)?;
        assert!(p.runtime.hit_pause.is_none());
        assert_eq!(p.runtime.resources.motions.object_damage_type(), Some(1));
        p.update(60, &Default::default(), None)?;
        assert!(enter(&mut p, original, &[]).is_err());
        assert_eq!(p.attack_state_code(), p.z_skill());
        enter(&mut p, Action::NormalAttack, &[0])?;
        assert_eq!(
            p.attack_state_code(),
            SwordmanAttackState::Normal.native_code()
        );
        assert!(p.runtime.resources.motions.object_damage_type().is_none());
        assert!(p.effects.animations[..2].iter().all(|e| !e.attached));
    }
    Ok(())
}
