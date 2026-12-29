//! 70979E…709963。受击回调与真实 19、16 在同一逻辑帧送达，观察席不能再自行抽一次。
use super::*;
use crate::{
    attack::AttackInfo, character::skill_use::SkillUseNotification,
    combat::character_hit::HitCharacter, jobs::gunner::mechanic::robots::valid_launch,
};
use dnf_protocol::peer::{SUMMON_MONSTER, USE_SKILL, UseSkillPacket};

/// 漫游偷学 42 后同帧承受两次攻击。改技能实例的概率、等级和寿命，验证召唤表而非待发队列。
#[test]
fn at_ranger_crisis_summon() -> Result<()> {
    let (a, maps) = antberr_archive();
    for (seat, source, guest, rank) in [(0, 11, 22, 1u8), (1, 22, 11, 5u8)] {
        let (room, mut from, mut to, [x, y, _]) = at_ranger_dance::rooms(a, maps, source, guest)?;
        let owner = [0x111, source];
        let make = |local: bool| -> Result<PlayerCharacter> {
            let mut p = PlayerCharacter::load_job(a, 5, [x as f32, y as f32, 0.], 0, 0, 60, 1)?;
            p.runtime.network_identity = Some(owner);
            p.skill_environment.network_identity = Some(owner);
            p.runtime.controlling = local;
            p.skill_environment.controlling = local;
            p.objects.install_scene(owner, !local, [].into());
            p.install_skills(a, &[[27, 5], [42, rank]])?;
            p.runtime
                .skills
                .skills
                .get_mut(&42)
                .unwrap()
                .data
                .level_info[0][usize::from(rank - 1)] = 100;
            let rx = &mut p.runtime.skills.skills.get_mut(&27).unwrap().data;
            rx.level_info[0][4] = 30 + i32::from(rank);
            rx.level_info[2][4] = 8100 + i32::from(rank);
            p.update(1, &Default::default(), None)?;
            Ok(p)
        };
        let (mut local, mut peer) = (make(true)?, make(false)?);
        let attack = AttackInfo {
            damage: 100.,
            ..Default::default()
        };
        assert!(local.has_hit_appendages());
        assert!(!peer.has_hit_appendages());
        for _ in 0..2 {
            local.receive_hit_appendages(&attack, false)?;
            peer.receive_hit_appendages(&attack, false)?;
        }
        let mut out = vec![];
        local.apply_notifications(Some(&mut out))?;
        let mut particles = crate::particle_scene::ParticleScene::default();
        for _ in 0..2 {
            from.resolve_monster_summons(a, &room.collision, &mut local, &mut particles, 1)?;
        }
        from.collect_peer(owner, [0; 2], 1, &mut out)?;
        let mut events = vec![];
        for message in transfer(seat, out)? {
            match message.opcode {
                USE_SKILL => {
                    let usage = UseSkillPacket::decode_body(&message.body)?;
                    assert_eq!([usage.network_id, usage.object_id], owner);
                    assert_eq!((usage.skill, usage.level), (42, rank));
                    peer.receive_skill_use(&SkillUseNotification {
                        skill: usage.skill,
                        level: usage.level,
                        remaining_mp: usage.remaining_mp,
                        run_skill_hooks: usage.run_skill_hooks,
                    })?;
                }
                SUMMON_MONSTER => {
                    let packet = SummonPacket::decode_body(&message.body)?;
                    assert_eq!(packet.source, owner);
                    assert_eq!(packet.monsters.len(), 1);
                    let row = &packet.monsters[0];
                    assert_eq!((row.index, row.action), (60002, 1));
                    assert_eq!(i32::from(row.level), 30 + i32::from(rank));
                    assert!(valid_launch(&row.data));
                    let mut bad = packet.clone();
                    bad.monsters[0].data[6] = 2;
                    assert!(!to.receive_summon(a, &room.collision, &peer, bad, 1)?);
                    assert!(to.receive_summon(a, &room.collision, &peer, packet.clone(), 1)?);
                    assert!(!to.receive_summon(a, &room.collision, &peer, packet, 1)?);
                }
                _ => continue,
            }
            events.push(message.opcode);
        }
        assert_eq!(events, [USE_SKILL, SUMMON_MONSTER]);
        for b in [&from, &to] {
            let robots = b
                .monsters
                .iter()
                .filter(|m| m.source() == Some(owner))
                .collect::<Vec<_>>();
            assert_eq!(robots.len(), 1);
            let m = robots[0];
            let end = m.created + 8100 + i32::from(rank);
            assert!(m.rx78_tint(end - 1501).is_none());
            assert!(m.rx78_tint(end - 1499).is_some());
        }
    }
    Ok(())
}
