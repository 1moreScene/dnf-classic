//! 4037 保留原出生点、地图类型、冷却和选招开关。只改变两席角色站位、耐久及随机种子。
use super::*;
use crate::character::runtime_resources::ActionOutput;
use std::collections::BTreeSet;

#[derive(Default)]
struct Trace {
    states: BTreeSet<u8>,
    casts: BTreeSet<u16>,
    handoffs: BTreeSet<u16>,
    born: BTreeSet<u16>,
    summoned: BTreeSet<u16>,
    removed: BTreeSet<[u16; 2]>,
    mind: BTreeSet<u16>,
}

impl Trace {
    /// 传输层重复投递数据报，双方按真实顺序验收罗特斯的控制权、攻击、目标、召唤与物件。
    fn relay(
        &mut self,
        from: &mut Battle,
        to: &mut Battle,
        a: &PlayerCharacter,
        b: &PlayerCharacter,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let pvf = &spine::catalog().0;
        let owner = from.monsters[0].identity();
        let sender = from.local_actor();
        let actor = [0x111, sender];
        let mut out = vec![];
        from.collect_peer(actor, [1, 0], now, &mut out)?;
        if out.is_empty() {
            return Ok(());
        }
        for msg in transfer(u8::from(sender == 22), out)? {
            let accepted = match msg.opcode {
                SET_MASTER | MOTION | SET_STATE | SET_HP => {
                    let Some(p) = ObjectMessage::decode(&msg, [1, 0], actor, |id| to.motion(id))?
                    else {
                        continue;
                    };
                    if p.identity() != owner {
                        continue;
                    }
                    if let ObjectMessage::SetMaster { actor, .. } = &p {
                        self.handoffs.insert(*actor);
                    }
                    if let ObjectMessage::State(s) = &p {
                        self.states.insert(s.state);
                        if s.state == 8 {
                            self.casts.insert(sender);
                        }
                        if s.state == 19 {
                            assert_eq!(s.arguments.last(), Some(&0xffff));
                            for t in s.arguments.chunks_exact(3) {
                                assert!(matches!(t, [0x111, 11 | 22, 3 | 8 | 15]));
                                self.mind.insert(t[1] as u16);
                            }
                        }
                    }
                    to.receive_object(sender, p, map)?
                }
                MONSTER_TARGET => {
                    let p = MonsterTargetPacket::decode_body(&msg.body)?;
                    if p.identity != owner {
                        continue;
                    }
                    to.receive_monster_target(sender, p, &[a, b], now)
                }
                MONSTER_AI_CONDITION => {
                    let rows = MonsterAICondition::decode_body(&msg.body)?;
                    let Some(r) = rows.iter().find(|r| r.object == owner) else {
                        continue;
                    };
                    // 06 换主后的 22h 也会重送相同条件，返回值仅表示条件是否改变。
                    let old = to.monsters[0].ai_condition();
                    let changed = to.receive_monster_ai_condition(sender, &[*r]);
                    let m = &to.monsters[0];
                    m.master() == Some(sender)
                        && m.ai_condition() == Some([r.hp, r.allies])
                        && changed == (old != m.ai_condition())
                        && m.lotus_chance == from.monsters[0].lotus_chance
                }
                CREATE_PASSIVE_OBJECT => {
                    let header = PassiveObjectHeader::decode(&msg.body)?;
                    if header.owner != Some(owner) {
                        continue;
                    }
                    self.born.insert(header.index);
                    match header.index {
                        48012 => {
                            let p = StationaryObjectPacket::<24>::decode_body(&msg.body)?;
                            let ok = to.receive_monster_warning(pvf, sender, &p, map, now)?;
                            assert!(!to.receive_monster_warning(pvf, sender, &p, map, now)?);
                            ok
                        }
                        1025 => {
                            let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                            let ok = to.receive_laser(sender, &p, map, now)?;
                            assert!(!to.receive_laser(sender, &p, map, now)?);
                            ok
                        }
                        30028 | 30029 | 1029 => {
                            let p = WarningChild::decode(&msg.body)?;
                            let ok = to.receive_monster_warning_child(sender, &p, now)?;
                            assert!(!to.receive_monster_warning_child(sender, &p, now)?);
                            ok
                        }
                        _ => panic!("罗特斯未核对的创建 {}", header.index),
                    }
                }
                SUMMON_MONSTER => {
                    let p = SummonPacket::decode_body(&msg.body)?;
                    if p.source != owner {
                        continue;
                    }
                    assert_eq!(p.monsters.len(), 1);
                    let row = &p.monsters[0];
                    assert_eq!(row.level, 36);
                    assert!(matches!(row.index, 250 | 252 | 253));
                    self.summoned.insert(row.index);
                    let ok = to.receive_summon(pvf, map, a, p.clone(), now)?;
                    assert!(!to.receive_summon(pvf, map, a, p, now)?);
                    ok
                }
                DESTROY_OBJECT => {
                    let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    if !to.monsters[0]
                        .objects
                        .instances
                        .iter()
                        .any(|o| o.peer_id == Some(id) && !o.dead)
                    {
                        continue;
                    }
                    self.removed.insert(id);
                    to.receive_object(sender, ObjectMessage::Destroy(id), map)?
                }
                _ => continue,
            };
            assert!(
                accepted,
                "4037 t={now} from={sender} opcode={:x} body={:?} 控制={:?} 观察={:?}",
                msg.opcode, msg.body, from.monsters[0].state, to.monsters[0].state
            );
        }
        Ok(())
    }
}

/// 1 至 3 号种子由房主近身。其余场次让另一席靠近，经 501BB0 自然交接后反向回放。
#[test]
fn spine_lotus_natural_peers() -> Result<()> {
    let (pvf, mut room, _, group) = spine::fixture(4037, 0, 37)?;
    let (_, maps) = spine::catalog();
    room.monster_difficulty.dungeon_index = Some(26);
    let MapInfo::Create(create) = &mut room.start.info else {
        unreachable!()
    };
    create.monsters[0].monster_type = 3;
    let map = &room.collision;
    let mut trace = Trace::default();
    let mut audio = BTreeSet::new();
    let mut observed = BTreeSet::new();
    let mut boxes = BTreeSet::new();
    let mut damage = BTreeSet::new();
    let mut objects = BTreeSet::new();
    let mut replica = BTreeSet::new();
    for (n, [dx, dy]) in [
        [230, 0],
        [360, 0],
        [70, 0],
        [243, -45],
        [270, -25],
        [240, 35],
        [278, 0],
        [243, 35],
    ]
    .into_iter()
    .enumerate()
    {
        let seed = n as u32 + 1;
        let mut host = Battle::load(pvf, maps, &room, false, 0)?;
        let mut peer = Battle::load(pvf, maps, &room, false, 0)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let origin = host.monsters[0].position();
        let [x, y, _] = origin;
        let near = [x - dx, y + dy, 0];
        let far = [x - 850, y, 0];
        let [pa, pb] = if seed <= 3 { [near, far] } else { [far, near] };
        let mut a = actor(pvf, 11, pa)?;
        let mut b = actor(pvf, 22, pb)?;
        let scene: Arc<[_]> = Arc::from([candidate_test::character(11, 0, pa), candidate_test::character(22, 1, pb)]);
        for (p, id) in [(&mut a, 11), (&mut b, 22)] {
            p.objects.install_scene([0x111, id], false, scene.clone());
            p.runtime.damage.random.borrow_mut().seed = seed;
            p.runtime.resources.motions.advance(0)?;
            assert!(p.runtime.can_receive_checked_hit());
            p.runtime.attack_enabled = false;
            p.runtime.attributes.set_base("[hp max]", 1_000_000)?;
            p.runtime.assign_hp(1_000_000, true);
        }
        for now in (0..=60000).step_by(20) {
            tick(&mut host, &mut a, &b, map, now, &mut damage)?;
            tick(&mut peer, &mut b, &a, map, now, &mut damage)?;
            for player in [&mut a, &mut b] {
                for event in player.runtime.resources.outputs.drain(..) {
                    match event {
                        ActionOutput::GlobalSound(tag)
                            if matches!(tag.as_str(), "LOTUS_ATK" | "R_BELIEVER_ALERT") =>
                        {
                            audio.insert(tag);
                        }
                        ActionOutput::SoundResource(tag)
                            if matches!(
                                tag.as_str(),
                                "LOTUS_READY" | "LOTUS_SWEEP" | "LOTUS_TWIST"
                            ) =>
                        {
                            audio.insert(tag);
                        }
                        _ => {}
                    }
                }
            }
            trace.relay(&mut host, &mut peer, &a, &b, map, now)?;
            trace.relay(&mut peer, &mut host, &b, &a, map, now)?;
            let h = &host.monsters[0];
            let p = &peer.monsters[0];
            assert_eq!(h.position(), origin);
            assert_eq!(p.position(), origin);
            assert_eq!(h.master(), p.master());
            assert_eq!(h.state, p.state, "4037 seed={seed} now={now}");
            if let State::Attack(i) = h.state {
                let skill = &h.data.skills[i];
                if observed.insert(skill.index) {
                    eprintln!("4037 seed={seed} now={now} slot={}", skill.index);
                }
                if let Some(f) = h.animation.frame
                    && skill.attack_at(h.attack_body(), f).is_some()
                    && !h.animation.clip.frames[f].attack_boxes.is_empty()
                {
                    boxes.insert(skill.index);
                }
                if matches!(skill.index, 0..=11 | 16) {
                    assert_eq!(layers(h), layers(p), "4037 seed={seed} now={now}");
                    assert_eq!(h.animation.speed_percent, p.animation.speed_percent);
                }
            }
            for (table, m) in [(&mut objects, h), (&mut replica, p)] {
                for o in &m.objects.instances {
                    table.insert(o.definition.index);
                }
            }
        }
    }
    eprintln!(
        "4037 natural={observed:?} boxes={boxes:?} damage={damage:?} objects={objects:?} replica={replica:?} states={:?} controller={:?} handoff={:?} born={:?} summoned={:?} removals={} mind={:?}",
        trace.states,
        trace.casts,
        trace.handoffs,
        trace.born,
        trace.summoned,
        trace.removed.len(),
        trace.mind
    );
    assert_eq!(observed, (0..17).collect());
    assert_eq!(boxes, (0..12).collect());
    assert_eq!(damage, (0..10).collect());
    assert!(
        [1025, 1029, 30028, 30029, 48012]
            .iter()
            .all(|i| objects.contains(i)
                && replica.contains(i)
                && trace.born.contains(&(*i as u16)))
    );
    assert!(trace.states.contains(&18) && trace.states.contains(&19));
    assert!(trace.handoffs.contains(&22));
    assert_eq!(trace.casts, BTreeSet::from([11, 22]));
    assert_eq!(trace.mind, BTreeSet::from([11, 22]));
    assert_eq!(trace.summoned, BTreeSet::from([250, 252, 253]));
    assert!(!trace.removed.is_empty());
    assert_eq!(audio.len(), 5, "{audio:?}");
    Ok(())
}

/// 只在角色 HP 下降且本体接触记录刚由未命中变为已命中时计入伤害，排除单独的落石和增援。
fn tick(
    battle: &mut Battle,
    player: &mut PlayerCharacter,
    other: &PlayerCharacter,
    map: &CNRDMap,
    now: i32,
    damage: &mut BTreeSet<usize>,
) -> Result<()> {
    player.runtime.resources.now_ms = now;
    let before = player.runtime.hp.value;
    let consumed = battle.monsters[0].consumed;
    battle.update(player, map, now, &[other])?;
    battle.resolve_zealots(&spine::catalog().0, map, player, now)?;
    let m = &battle.monsters[0];
    if !consumed
        && m.consumed
        && player.runtime.hp.value < before
        && let State::Attack(i) = m.state
    {
        damage.insert(m.data.skills[i].index);
    }
    Ok(())
}
