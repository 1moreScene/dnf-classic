//! 63F02E..63F1DA 由施法者一侧的阵选择目标，子对象真正命中后才开始附身。
use crate::global::object::IsMyControlObject;
use crate::global::status::IsValidActiveStatus;
use super::*;
use crate::action::{Key, Kind};
use crate::character::equipment_effects::object_in_range;
use crate::combat::relation::EnemyRelationContext;
use crate::passive_object::epidemic_rasa::Parameters;
use dnf_protocol::peer::WarningData;

/// 63EE40..63EFE6 按当前 HP 严格递增，HP 相等时保留先遇到的对象。
fn select(
    w: &ObjectWorld,
    occupied: &std::collections::HashMap<[u16; 2], [bool; 3]>,
    center: [i32; 3],
    owner: [u16; 2],
    team: i32,
    confused: bool,
    mode: i32,
) -> Option<[i32; 3]> {
    let mut best = 0;
    let mut position = None;
    for c in w.action_scene() {
        let Some(hp) = c.hp.filter(|&hp| hp > best) else {
            continue;
        };
        let (Some(id), Some(other)) = (c.network, c.team) else {
            continue;
        };
        if !c.alive || c.key == Key::Character(owner) || matches!(c.kind, Kind::Passive(_)) {
            continue;
        }
        let character = matches!(c.kind, Kind::Character(_) | Kind::Apc);
        if !object_in_range(center, c.position, 233)
            || !EnemyRelationContext::character(mode, team, other, confused, false, character)
            || occupied
                .get(&id)
                .is_some_and(|slots| slots.iter().all(|&v| v))
        {
            continue;
        }
        best = hp;
        position = Some(c.position);
    }
    position
}

/// 63F0D3..63F164 的两个时长使用短整数，余下四个短整数按角色、阵的顺序写入。
fn parameters(v: &mut Values<'_>, owner: [u16; 2], field: [u16; 2], seed: u32) -> Box<Parameters> {
    let mut data = [0; 12];
    let values = [
        v.level(75, 1) as u16,
        v.level(75, 5) as u16,
        owner[0],
        owner[1],
        field[0],
        field[1],
    ];
    for (slot, n) in data.chunks_exact_mut(2).zip(values) {
        slot.copy_from_slice(&n.to_le_bytes());
    }
    Box::new(Parameters { data, seed })
}

impl Techniques {
    /// 63F066 以阵心为原点寻找敌人，施法者可以离开阵的范围。
    pub(super) fn advance_rasa(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if !IsMyControlObject(r) || !self.objects.contains_key(&20042) {
            return Ok(());
        }
        let Some(owner) = r.network_identity else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        let mut due = Vec::new();
        for o in &mut w.instances {
            if o.definition.index == 20040 && o.rasa_warning_due(now) {
                due.push((o.id, o.position(), o.local_identity()));
            }
        }
        if due.is_empty() {
            return Ok(());
        }
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let confused =
            IsValidActiveStatus(r, crate::character::active_status::ActiveStatus::Confuse);
        let team = w
            .action_scene()
            .iter()
            .find(|c| c.network == Some(owner))
            .and_then(|c| c.team)
            .unwrap_or_else(|| r.combat_team().into());
        let occupied = w.rasa_occupancy();
        for (field, center, identity) in due {
            if let Some(p) = select(w, &occupied, center, owner, team, confused, v.modifier.mode) {
                let params = parameters(&mut v, owner, identity, r.resources.statuses.room_seed);
                w.rasa_warning(self.objects[&20042].clone(), field, p, params, None, now)?;
            }
        }
        Ok(())
    }
    /// 63E8B0 收到的两个对象标识分别指向施法角色与本次召唤的阵。
    pub(in crate::jobs::swordman::techniques) fn receive_rasa(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        h: PassiveObjectHeader,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let (Some(owner), Some(def)) = (r.network_identity, self.objects.get(&20042)) else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || h.index != 48012
            || h.parameter != 1
            || h.identity[0] != passive_network(seat)
            || h.identity[1] == u16::MAX
            || w.instances.iter().any(|o| o.local_identity() == h.identity)
        {
            return Ok(false);
        }
        let Some(o) = w.instances.iter().find(|o| {
            o.definition.index == 20040 && !o.dead && o.peer_id.is_some() && o.peer_id == h.owner
        }) else {
            return Ok(false);
        };
        let Ok(p) = StationaryObjectPacket::<36>::decode_body(body) else {
            return Ok(false);
        };
        let [x, y, z] = p.position;
        if z != 0
            || p.direction != o.motion.right.into()
            || !object_in_range(o.position(), p.position.map(i32::from), 233)
        {
            return Ok(false);
        }
        // 63E8D5、63E907 读取发包时确定的两个时长。身份仍须绑定本角色和实际召唤阵。
        let mut data = [0; 12];
        data[..4].copy_from_slice(&p.data[24..28]);
        if data[..2] == [0; 2] || data[2..4] == [0; 2] {
            return Ok(false);
        }
        for (d, value) in data[4..]
            .chunks_exact_mut(2)
            .zip(owner.into_iter().chain(o.local_identity()))
        {
            d.copy_from_slice(&value.to_le_bytes());
        }
        let params = Box::new(Parameters {
            data,
            seed: r.resources.statuses.room_seed,
        });
        let position = [x, y, i16::from_le_bytes([p.data[10], p.data[11]])];
        let expected = WarningData {
            index: 20042,
            level: 0,
            position,
            direction: params.right().into(),
            speed: 100,
        };
        if p.data != expected.with_rasa(params.data) {
            return Ok(false);
        }
        w.rasa_warning(
            def.clone(),
            o.id,
            position.map(i32::from),
            params,
            Some(p.identity),
            now,
        )?;
        Ok(true)
    }
}

/// 施法者站在阵外。两端走真实预警、子对象与状态封包，仅首次命中回调由测试注入。
#[test]
fn epidemic_rasa_warning_and_binding() -> Result<()> {
    use crate::action::Candidate;
    use crate::combat::target_kind::TargetKind;
    use crate::jobs::player::PlayerCharacter;
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, SET_STATE, SetStatePacket, WarningChild};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let owner = [0x111, 22];
    let center = [550, 100, 0];
    let field = [passive_network(1), 58];
    let actor = |uid, x, hp, team| Candidate {
        key: Key::Monster([0x211, uid]),
        network: Some([0x211, uid]),
        kind: Kind::Monster(1),
        position: [x, 100, 0],
        hp: Some(hp),
        max: Some(hp),
        alive: true,
        level: 60,
        team: Some(team),
        right: true,
        mp: None,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    let scene: Arc<[_]> = Arc::from([
        actor(1, 600, 80, 1),
        actor(2, 620, 99, 1),
        actor(3, 630, 99, 1),
        actor(4, 784, 150, 1),
        actor(5, 550, 180, 0),
    ]);
    let make = |remote: bool| -> Result<_> {
        let mut p = PlayerCharacter::load_job(&a, 0, [100., 100., 0.], 0, 0, 60, 2)?;
        p.runtime.network_identity = Some(owner);
        p.install_skills(&a, &[[75, 1]])?;
        p.runtime.controlling = !remote;
        p.objects.install_scene(owner, remote, scene.clone());
        let mut t = Techniques::default();
        t.load_ghost(&a, &mut p.runtime, 75, &mut vec![])?;
        let id = p.objects.create_at_level(
            t.objects[&20040].clone(),
            center.map(|n| n as f32),
            true,
            0,
            1,
        )?;
        p.objects.bind_equipment(id, field)?;
        p.objects.instances[0].install_rasa_field(20000, 250. / 233., 1000)?;
        Ok((p, t))
    };
    let (mut p, mut t) = make(false)?;
    let (mut peer, mut remote) = make(true)?;
    // 预警中的寿命取控制端已写入的值。接收端当帧换装不应使合法预警被拒绝。
    peer.skill_environment.modifier.slots[0]
        .equipment
        .push(crate::skill::SkillModification {
            job: 0,
            mode: 14,
            source: crate::skill::SkillDataSource::LevelInfo,
            skill: 75,
            index: 1,
            operation: 0,
            amount: 123,
        });
    assert!(crate::global::motion::GetDistanceObject(center, p.runtime.position(), false) > 233);
    assert_eq!(
        select(
            &p.objects,
            &p.objects.rasa_occupancy(),
            center,
            owner,
            0,
            false,
            0
        ),
        Some([620, 100, 0])
    );
    let target = [0x211, 2];
    let mut warned = 0;
    let mut children = 0;
    let mut pulses = 0;
    for now in (0..=9000).step_by(20) {
        for (actor, tech) in [(&mut p, &mut t), (&mut peer, &mut remote)] {
            actor.runtime.resources.now_ms = now;
            actor.objects.advance_with_source(
                now,
                actor.runtime.position(),
                true,
                None,
                Some(crate::skill::SkillSource {
                    skills: &actor.runtime.skills,
                    modifier: &mut actor.skill_environment.modifier,
                }),
            )?;
            tech.advance_rasa(
                &mut actor.runtime,
                &mut actor.objects,
                &mut actor.skill_environment.modifier,
            )?;
        }
        assert!(peer.objects.take_messages().is_empty());
        for m in p.objects.take_messages() {
            if m.opcode == CREATE_PASSIVE_OBJECT {
                let h = PassiveObjectHeader::decode(&m.body)?;
                if h.index == 48012 {
                    warned += 1;
                    if warned == 1 {
                        assert_eq!(now, 1000);
                    }
                    assert_eq!(h.owner, Some(field));
                    assert!(!peer.receive_mastery_object(&m.body, 2, now)?);
                    let mut bad = m.body.clone();
                    let i = bad.len() - 4;
                    bad[i] ^= 1;
                    assert!(!peer.receive_mastery_object(&bad, 1, now)?);
                    assert!(peer.receive_mastery_object(&m.body, 1, now)?);
                    assert!(!peer.receive_mastery_object(&m.body, 1, now)?);
                } else {
                    let child = WarningChild::decode(&m.body)?;
                    assert_eq!(h.index, 20042);
                    assert!(peer.objects.receive_warning_child(&child, now)?);
                    assert!(!peer.objects.receive_warning_child(&child, now)?);
                    children += 1;
                }
            } else if m.opcode == SET_STATE {
                let state = SetStatePacket::decode_body(&m.body)?;
                peer.objects.receive_state_with_source(
                    &state,
                    now,
                    Some(crate::skill::SkillSource {
                        skills: &peer.runtime.skills,
                        modifier: &mut peer.skill_environment.modifier,
                    }),
                )?;
                if let [status] = state.arguments.as_slice() {
                    pulses += 1;
                    for w in [&p.objects, &peer.objects] {
                        let o = w
                            .instances
                            .iter()
                            .find(|o| o.peer_id == Some([state.network_id, state.object_id]))
                            .unwrap();
                        let slot = &o.attack.as_ref().unwrap().active_status[0];
                        assert_eq!(
                            (slot.status, slot.level, slot.duration),
                            (*status, 36, 10000)
                        );
                        assert_eq!(slot.probability, 100.);
                        assert_eq!(
                            slot.parameters,
                            if *status == 5 { vec![80, 3] } else { vec![350] }
                        );
                        assert!(o.excludes_target([0x211, 3]));
                    }
                }
            }
        }
        for player in [&mut p, &mut peer] {
            let w = &mut player.objects;
            for o in w
                .instances
                .iter_mut()
                .filter(|o| o.definition.index == 20042)
            {
                if o.rasa_binding().is_none()
                    && !o.attack_boxes().is_empty()
                    && o.position()[0] == 620
                {
                    assert!(o.shows_flying_monster_mark());
                    o.record_monster_hit(target);
                    o.bind_rasa(
                        target,
                        TargetKind::Champion,
                        [1.; 2],
                        88,
                        now,
                        &mut crate::skill::SkillSource {
                            skills: &player.runtime.skills,
                            modifier: &mut player.skill_environment.modifier,
                        },
                    )?;
                    assert_eq!(o.shows_flying_monster_mark(), o.rasa_binding().is_none());
                    o.complete_hit(false, false)?;
                }
            }
        }
    }
    assert!(
        children >= 3 && warned >= children && pulses >= 3,
        "{children} {warned} {pulses}"
    );
    for w in [&mut p.objects, &mut peer.objects] {
        assert_eq!(w.rasa_slots(target), [true; 3]);
        assert_eq!(
            select(w, &w.rasa_occupancy(), center, owner, 0, false, 0),
            Some([630, 100, 0])
        );
        let mut changes = Vec::new();
        let mut fields = crate::character::equipment_effects::AuraChanges::default();
        w.collect_rasa(&mut changes, &mut fields);
        assert!(fields.status_changes(Some(target), 9040).next().is_none());
        assert_eq!(changes.len(), 9);
        for c in changes.chunks_exact(3) {
            assert_eq!(
                c.iter().map(|(_, v)| (v.kind, v.value)).collect::<Vec<_>>(),
                [(10, -32.), (5, -2400.), (34, -20.)]
            );
        }
        w.instances
            .iter_mut()
            .find(|o| o.definition.index == 20040)
            .unwrap()
            .destroy()?;
        w.advance(9040, [100, 100, 0], true)?;
        assert_eq!(w.rasa_slots(target), [true; 3]);
        w.advance(21000, [100, 100, 0], true)?;
        assert_eq!(w.rasa_slots(target), [false; 3]);
    }
    Ok(())
}
