//! 21019 的本机攻击判交给受体控制席，在同一爆点上分别检查前五次和后续反馈。
use super::*;
use crate::{
    character::StateRequest,
    jobs::fighter::{FighterState, brawler_venom::BLAST},
};
use dnf_protocol::peer::{DestroyObjectPacket, SkillEffectPacket};

/// 发送端负责十五次爆炸和 13h。怪物控制者在另一席，限次、击中特效与 14h 均独立验证。
#[test]
fn fighter_brawler_venom_overflow_monsters() -> Result<()> {
    let (a, mut room, _, party) = map_fixture(3, 60)?;
    let MapInfo::Create(info) = &mut room.start.info else {
        unreachable!()
    };
    let mut second = info.monsters[0].clone();
    second.monster_unique_id += 1;
    info.monsters.push(second);
    let maps = MapCatalog::load(&a)?;
    let mut source = Battle::load(&a, &maps, &room, false, 0)?;
    let mut receiver = Battle::load(&a, &maps, &room, false, 0)?;
    let mut p = PlayerCharacter::load_job(&a, 1, [400., 230., 0.], 0, 0, 60, 3)?;
    let mut q = PlayerCharacter::load_job(&a, 1, [400., 230., 0.], 0, 0, 60, 3)?;
    let other = actor(&a, 22, [160, 230, 0])?;
    let owner = [0x111, 11];
    for (b, who, seat) in [(&mut source, &mut p, 11), (&mut receiver, &mut q, 22)] {
        b.install_control(seat, Some(party), 0);
        for m in &mut b.monsters {
            m.set_master(Some(22), 0);
            m.next_think = i32::MAX;
            m.animation.advance(0)?;
            m.hp = m.max_hp();
        }
        who.install_skills(&a, &[[64, 1]])?;
        who.runtime.network_identity = Some(owner);
        who.runtime.controlling = seat == 11;
        who.runtime.physics.locally_controlled = seat == 11;
        who.runtime.resources.facing = MovementDirection::Right;
        who.runtime.damage.clock = || 0;
        who.objects.install_scene(owner, seat != 11, [].into());
        who.update(0, &Default::default(), None)?;
        who.runtime.physics.axes[2].position = 120.;
        who.receive_state(&StateRequest {
            state: CharacterState::for_job(FighterState::PoisonMist),
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut reports = 0;
    for now in (10..=6500).step_by(10) {
        for who in [&mut p, &mut q] {
            who.update(now, &Default::default(), None)?;
            if now == 1800 {
                who.receive_state(&StateRequest {
                    state: CharacterState::for_job(FighterState::PoisonMistExplosion),
                    arguments: vec![],
                    priority: 1,
                    sent: true,
                })?;
            }
        }
        for msg in p.take_venom_effects() {
            assert!(q.receive_poison_mist(SkillEffectPacket::decode_body(&msg.body)?)?);
        }
        let mut packets = vec![];
        p.objects.publish_creations(0, &mut packets)?;
        for msg in packets {
            assert!(
                q.receive_venom_object(&msg.body, 0)?,
                "{now} {:?} {:?} {:?}",
                dnf_protocol::peer::PassiveObjectHeader::decode(&msg.body)?.index,
                p.runtime.action.state,
                q.runtime.action.state
            );
        }
        if let Some(r) = p.runtime.pending_request() {
            q.receive_state(r)?;
        }
        p.apply_local_notifications()?;
        for i in 0..p.objects.instances.len() {
            let o = &p.objects.instances[i];
            if o.definition.index != u32::from(BLAST)
                || o.attack_box_slice().is_empty()
                || !seen.insert(o.local_identity())
            {
                continue;
            }
            let id = o.local_identity();
            let point = CollisionBox::from_bounds(o.attack_box_slice()[0])
                .in_world(o.position(), o.motion.right)
                .center();
            let n = seen.len();
            // 只控制 STUCK 概率和受体站位。攻击框、命中序号、13h 和 14h 均取实际消费者。
            p.runtime.attributes.stuck_on_attack = if n <= 5 { 1000. } else { -1000. };
            for j in 0..if n == 6 { 2 } else { 1 } {
                for b in [&mut source, &mut receiver] {
                    b.monsters[j].position = point.map(|v| v as f32);
                }
                let hp = receiver.monsters[j].hp;
                let state = receiver.monsters[j].state;
                let before = [source.effects.len(), receiver.effects.len()];
                let mut frame = PartyFrame {
                    map_targets: &[],
                    controller: false,
                    others: &[&other],
                    before: &[],
                    after: &[],
                    seat: 0,
                    winds: &mut source.winds,
                    summons: &mut source.summons,
                    monster_hit: None,
                    player_object_count: p.objects.instances.len(),
                    projectile_count: 0,
                    target_hit: &mut source.target_hit,
                    equipment_hits: &mut source.equipment_hits,
                    hits: &mut source.hits,
                    score: &mut source.score,
                };
                source.monsters[j].attacked_by(
                    &mut p,
                    &source.rules,
                    now,
                    &mut source.effects,
                    &mut frame,
                    Some(i),
                )?;
                assert_eq!(source.hits.len(), 1, "第 {n} 个爆点，受体 {j}");
                let hit = HitPacket::decode_body(&source.hits.pop().unwrap().encode_body())?;
                assert_eq!((hit.attacker, hit.stuck), (id, n <= 5));
                assert!(receiver.receive_hit(&mut q, hit.clone())?);
                assert!(!receiver.receive_hit(&mut q, hit)?);
                assert!(source.monsters[j].take_damage_reports().is_empty());
                let values = receiver.monsters[j].take_damage_reports();
                if j == 0 {
                    assert!(values.is_empty());
                    assert_eq!(receiver.monsters[j].hp, hp);
                    assert_eq!(receiver.monsters[j].state, state);
                    assert_eq!(
                        [source.effects.len(), receiver.effects.len()],
                        before.map(|v| v + usize::from(n <= 5))
                    );
                } else {
                    assert_eq!(values.len(), 1);
                    let report = HpDamagePacket::decode_body(&values[0].message().body)?;
                    assert!(report.damage > 0 && report.applied > 0);
                    assert!(source.receive_damage(22, report, &room.collision)?);
                    reports += 1;
                }
                assert_eq!(source.monsters[j].hp, receiver.monsters[j].hp);
            }
        }
        let mut removed = vec![];
        p.objects.publish_removals(&mut removed)?;
        for msg in removed {
            q.objects
                .receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?;
        }
    }
    assert_eq!((seen.len(), reports), (15, 1));
    for who in [&p, &q] {
        assert!(who.objects.instances.is_empty() && who.objects.effects.is_empty());
    }
    Ok(())
}
