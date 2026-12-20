//! 鬼印珠经快捷键、角色动作、15、真实怪物碰撞和 13 重放，只有怪物控制方扣血。
use super::*;

/// 第二席施法，第一席控制哥布林。接收方独立保存物件时钟，重复通知不得再次命中。
#[test]
fn reflect_guard_bead_monster() -> Result<()> {
    let (pvf, room, mut host, party) = fixture()?;
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    host.install_control(11, Some(party.clone()), 0);
    guest.install_control(22, Some(party), 0);
    let other = actor(&pvf, 11, [360, 60, 0])?;
    let make = |local| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 0, 0, 60, 4)?;
        p.runtime.network_identity = Some([0x111, 22]);
        p.runtime.resources.facing = MovementDirection::Right;
        p.runtime.controlling = local;
        p.runtime.damage.clock = || 0;
        p.objects.remote = !local;
        p.install_skills(&pvf, &[[47, 5], [2, 1]])?;
        let slots = &mut p.runtime.skill_input.entries;
        for (slot, id) in [47, 2].into_iter().enumerate() {
            let at = slots
                .iter()
                .position(|s| *s == Some(id))
                .context("missing shortcut")?;
            slots.swap(slot, at);
        }
        Ok(p)
    };
    let (mut owner, mut mirror) = (make(true)?, make(false)?);
    let mut keys = crate::input::BindingInputContext::default();
    let mut hits = Vec::new();
    let mut launches = Vec::new();
    let mut source = None;
    for now in (10..=5000).step_by(10) {
        let bindings = &mut owner.skill_environment.bindings;
        for (index, at) in [10, 1600].into_iter().enumerate() {
            keys.primary.set_key(bindings.shortcuts[index], now == at);
        }
        let held = bindings.sample(&mut keys, &mut owner.runtime, true);
        owner.update(now, &held, None)?;
        mirror.update(now, &Default::default(), None)?;
        let request = owner.runtime.pending_request().cloned();
        owner.apply_local_notifications()?;
        if let Some(request) = request {
            mirror.receive_state(&request)?;
        }
        let mut messages = vec![];
        owner.objects.publish_creations(1, &mut messages)?;
        for msg in messages
            .iter()
            .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        {
            let h = PassiveObjectHeader::decode(&msg.body)?;
            assert!(mirror.receive_mastery_object(&msg.body, 1, now)?);
            launches.push(h.index);
            if h.index == 20032 {
                let o = &mut owner.objects.instances[0];
                source = Some(o.local_identity());
                let [x, y, _] = o.position();
                let attack = o.attack.as_mut().unwrap();
                assert_eq!(attack.hit_integer, 100);
                attack.stuck = -100.;
                for battle in [&mut host, &mut guest] {
                    let m = &mut battle.monsters[0];
                    m.position = [(x + 42) as f32, y as f32, 0.];
                    m.hp = 100000;
                    m.set_master(Some(11), now);
                    m.animation.advance(now)?;
                }
            }
        }
        let Some(source) = source else { continue };
        if launches.last() == Some(&20048) {
            break;
        }
        guest.update(&mut owner, &room.collision, now, &[&other])?;
        for packet in std::mem::take(&mut guest.hits) {
            if packet.attacker != source {
                continue;
            }
            assert!(!packet.stuck);
            let object = &owner.objects.instances[0];
            hits.push((now, object.position()[0]));
            let packet = HitPacket::decode_body(&packet.encode_body())?;
            let hp = host.monsters[0].hp;
            assert!(host.receive_hit(&mut mirror, packet.clone())?);
            assert!(!host.receive_hit(&mut mirror, packet)?);
            assert!(host.monsters[0].hp < hp);
            assert_eq!(guest.monsters[0].hp, 100000);
        }
        if let Some((at, x)) = hits.last().copied() {
            for p in [&owner, &mirror] {
                if let Some(o) = p.objects.instances.first() {
                    if now - at <= 100 {
                        assert_eq!(o.position()[0], x, "{now} {hits:?}");
                    }
                }
            }
        }
    }
    assert_eq!(hits.len(), 10, "{hits:?}");
    // 93D260 按累计有效时间计算，乘单精度比例再截断。50 毫秒一段的整数位移并不恒为 9。
    let offsets = [0, 8, 17, 27, 35, 45, 54, 63, 71, 81];
    for (n, dx) in offsets.into_iter().enumerate() {
        assert_eq!(
            hits[n],
            (hits[0].0 + 150 * n as i32, hits[0].1 + dx),
            "{hits:?}"
        );
    }
    assert_eq!(launches, vec![20032, 20048]);
    // 原第 4 帧两声和每次真实命中的 hit wav 各有独立来源，重复 13 不得再次产生。
    for p in [&owner, &mirror] {
        for (sound, expected) in [("GHOST_BALL", 1), ("SM_RETURN_DISK", 1), ("BECK_HIT", hits.len())] {
            assert_eq!(p.runtime.resources.outputs.iter().filter(|e| matches!(
                e, crate::character::runtime_resources::ActionOutput::SoundResource(name) if name == sound
            )).count(), expected, "{sound} local={}", p.runtime.controlling);
        }
    }
    Ok(())
}
