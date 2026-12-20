//! 使用真实副本怪物、攻击框、伤害与控制席验证怖拉修的死亡回调。
use super::*;

/// 真实战斗消费 11、33 号属性，本体击杀后只产生一条 1A，离阵后属性恢复。
#[test]
fn soulbringer_blache_kill() -> Result<()> {
    use crate::character::equipment_effects::AuraActor;
    let (pvf, room, mut battle, party) = fixture()?;
    let owner = [0x111, 11];
    battle.install_control(11, Some(party), 0);
    let mut p = PlayerCharacter::load_job(&pvf, 0, [180., 165., 0.], 1, 0, 60, 2)?;
    p.runtime.network_identity = Some(owner);
    p.install_skills(&pvf, &[[87, 1], [84, 5], [75, 1]])?;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 6,
            ..Default::default()
        });
    for (slot, id) in [87, 84, 75].into_iter().enumerate() {
        let entries = &mut p.runtime.skill_input.entries;
        let i = entries.iter().position(|e| *e == Some(id)).unwrap();
        entries.swap(i, slot);
    }
    let mut dev = crate::input::BindingInputContext::default();
    let mut hits = vec![];
    let mut slowed = false;
    let mut spawned = false;
    for now in (10..=15500).step_by(10) {
        let b = &mut p.skill_environment.bindings;
        for (i, at) in [4700, 200, 2400].into_iter().enumerate() {
            dev.primary.set_key(b.shortcuts[i], now == at);
        }
        let held = b.sample(&mut dev, &mut p.runtime, true);
        p.update(now, &held, None)?;
        p.apply_local_notifications()?;
        let _ = p.skill_environment.inventory.take_request();
        if let Some(swamp) = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 20053 && !o.dead)
        {
            let point = swamp.position();
            let target = battle.monsters[0].identity();
            let actors = [
                AuraActor {
                    identity: owner,
                    team: 0,
                    position: p.runtime.position(),
                    excluded: false,
                },
                AuraActor {
                    identity: target,
                    team: 1,
                    position: point,
                    excluded: false,
                },
            ];
            let fields = battle.object_aura_changes(now, &actors, std::iter::once(&mut p));
            battle.sync_equipment_auras(std::iter::empty(), &fields)?;
            let m = &battle.monsters[0];
            if !spawned {
                assert!(m.modified("[move speed]", 1000) < 1000);
                assert!(m.attack_stuck_penalty() > 0.);
                slowed = true;
            }
        }
        if let Some(body) = p
            .objects
            .instances
            .iter_mut()
            .find(|o| o.definition.index == 20054 && !o.dead)
        {
            let [x, y, _] = body.position();
            if !spawned {
                let m = &mut battle.monsters[0];
                m.hp = 1;
                m.position = [x as f32, y as f32, 0.];
                m.set_master(Some(11), now);
                spawned = true;
            }
            if let Some(attack) = &mut body.attack {
                attack.stuck = -100.;
            }
            battle.update(&mut p, &room.collision, now, &[])?;
            hits.extend(p.take_absorptions());
        }
    }
    assert!(slowed && spawned);
    assert_eq!(battle.monsters[0].hp, 0);
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].skill, hits[0].identity), (87, owner));
    let m = &battle.monsters[0];
    assert_eq!(m.attack_stuck_penalty(), 0.);
    assert_eq!(m.modified("[move speed]", 1000), 1000);
    assert!(p.runtime.common_skills.active(87));
    Ok(())
}
