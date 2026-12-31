use super::*;
use crate::{
    combat::{character_hit::HitCharacter, hit_receive::HitCallback},
    random::SeededRandom,
};

/// 沿用同一命中序列，只有五个 CNShootingStarExp 登记会清掉已开始但未满的计数。
#[test]
fn explosion_members() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let d = crate::character::fire_bomb::Definition::load(&a, 3, 1000, 0)?;
    let mut p = PlayerCharacter::load_job(&a, 3, [330., 230., 0.], 0, 0, 60, 3)?;
    for id in [30067, 30363, 40005, 40008, 48031] {
        assert!(!p.fire_bomb_contact(d.clone(), 0)?);
        for other in [30250, 48028, 40007, 48030, 0] {
            p.passive_contact(other);
            assert_eq!(p.fire_bomb.as_ref().unwrap().count(), 1);
        }
        p.passive_contact(id);
        p.passive_contact(id);
        let count = p.fire_bomb.as_ref().unwrap().count();
        assert_eq!(count, 0);
        println!("P7 explosion {id} {count}");
    }
    Ok(())
}

/// 5A67D5 在 +264 前后各阶段核对共享随机源。用同一随机序列覆盖命中、未命中和观察端。
#[test]
fn swing_weapon_contact() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for (weapon, own, stuck, swing, trigger) in [
        (33061, false, true, true, true),
        (0, true, true, true, true),
        (33061, true, false, true, true),
        (33061, true, true, false, true),
        (33061, true, true, true, false),
        (33061, true, true, true, true),
    ] {
        let mut p = PlayerCharacter::load_job(&a, 3, [330., 230., 0.], 0, 0, 60, 3)?;
        let r = &mut p.runtime;
        r.network_identity = Some([0x111, 7]);
        r.controlling = own;
        r.resources.worn_ids[9] = weapon;
        if swing {
            r.action.state = CharacterState::for_job(crate::jobs::mage::MageState::Swing);
        }
        let seed = (0..1000)
            .find(|&seed| (SeededRandom { seed }.next_value() % 100 < 5) == trigger)
            .unwrap();
        r.damage.clock = || 0;
        r.damage.random.borrow_mut().seed = seed;
        let mut expected = SeededRandom { seed };
        let hp = r.hp.value;
        for stage in [
            HitCallback::AttackerBefore,
            HitCallback::TargetBefore,
            HitCallback::Attacker,
            HitCallback::Target,
            HitCallback::AttackerAfter,
            HitCallback::TargetAfter,
        ] {
            if stage == HitCallback::Attacker && own && stuck && swing && weapon == 33061 {
                expected.next_value();
            }
            p.hit_notification(stage, stuck)?;
            assert_eq!(p.runtime.damage.random.borrow().seed, expected.seed);
            println!(
                "P7 swing {weapon} {own} {swing} {stuck} {trigger} {stage:?} {} {}",
                expected.seed, p.runtime.hp.value
            );
        }
        assert_eq!(
            p.runtime.hp.value,
            if own && stuck && swing && trigger && weapon == 33061 {
                0
            } else {
                hp
            }
        );
    }
    Ok(())
}
