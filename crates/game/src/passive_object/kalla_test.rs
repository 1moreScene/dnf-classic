use super::*;
use crate::combat::{character_hit::receive_attack_hit, damage::DamageRules};
use crate::jobs::player::PlayerCharacter;
use dnf_protocol::peer::HitPacket;

const OWNER: Identity = [0x111, 11];
const TARGET: Identity = [0x111, 22];

/// 使用真实鬼泣技能列，保持两端等级与场景完全相同。
fn actor(a: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 0, [300., 180., 0.], 0, 0, 60, 2)?;
    p.install_skills(a, &[[82, 1]])?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.objects
        .install_scene(OWNER, remote, Arc::from([victim()]));
    Ok(p)
}

/// 候选对象提供目标转身时沿 X 轴镜像所需的初始方向。
fn victim() -> Candidate {
    Candidate {
        key: Key::Character(TARGET),
        network: Some(TARGET),
        kind: Kind::Character(0),
        team: Some(1),
        position: [400, 180, 0],
        right: true,
        level: 60,
        hp: Some(100),
        max: Some(100),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    }
}

/// 读取 PVF 的 5、6、7 列，测试不依赖具体等级的间隔或次数。
fn data(p: &mut PlayerCharacter) -> Vec<u8> {
    let s = &p.runtime.skills.skills[&82];
    let m = &mut p.skill_environment.modifier;
    let mut out = vec![crate::global::skill::GetLevelData(s, 5, s.level, Some(m)) as u8];
    out.extend((crate::global::skill::GetLevelData(s, 6, s.level, Some(m)) as u16).to_le_bytes());
    out.extend(crate::global::skill::GetPower(s, 7, Some(m)).to_le_bytes());
    out
}

/// 真实 13 回调验证地面、空中命中与 STUCK；15 复用职业分派，验证拒绝重放和错目标。
#[test]
fn kalla_shadow_hit_and_peer() -> Result<()> {
    let a = crate::test_archive()?;
    let rules = DamageRules::load(&a)?;
    for index in [20045, 20046] {
        let mut p = actor(&a, false)?;
        let mut replica = actor(&a, true)?;
        let mut v = PlayerCharacter::load_job(&a, 0, [400., 180., 0.], 0, 0, 60, 3)?;
        v.runtime.network_identity = Some(TARGET);
        v.runtime.hp.value = v.runtime.attributes.integer("[hp max]")?;
        let data = data(&mut p);
        let params = Parameters::parse(&data)?;
        let shadow = Arc::new(ObjectDefinition::load(&a, index)?);
        let attack = crate::global::skill::GetPower(&p.runtime.skills.skills[&82], 1, Some(&mut p.skill_environment.modifier));
        p.objects
            .create_at_level(shadow.clone(), [390., 180., 50.], true, 0, attack)?;
        let mut obj = p.objects.instances.pop().unwrap();
        obj.install_kalla_shadow(&data)?;
        assert!(obj.install_kalla_shadow(&data[..6]).is_err());
        let mut packet = HitPacket {
            attacker: obj.local_identity(),
            target: TARGET,
            contact_x_bits: 385f32.to_bits(),
            contact_remaining: [180, 40, 10, 0, 20],
            stuck: true,
            random_seed: 123,
        };
        assert!(receive_attack_hit(&packet, &mut p, &mut v, &rules, Some(&mut obj))?.received);
        assert!(!p.runtime.has_kalla_contacts());
        assert!(obj.contact_effects.is_empty());
        p.objects
            .create_at_level(shadow, [390., 180., 50.], true, 0, attack)?;
        let mut obj = p.objects.instances.pop().unwrap();
        obj.attack.as_mut().unwrap().damage = attack as f32;
        obj.install_kalla_shadow(&data)?;
        packet.attacker = obj.local_identity();
        packet.stuck = false;
        assert!(receive_attack_hit(&packet, &mut p, &mut v, &rules, Some(&mut obj))?.received);
        assert!(p.runtime.has_kalla_contacts());
        assert_eq!(obj.contact_effects.len(), 1);
        obj.move_collision(0)?;
        assert_eq!(obj.contact_effects.len(), 1);
        p.update(10, &Default::default(), None)?;
        assert!(!p.runtime.has_kalla_contacts());
        let mut msgs = vec![];
        p.objects.publish_creations(0, &mut msgs)?;
        assert_eq!(msgs.len(), 1);
        let payload = &msgs[0].body;
        let creation = StationaryObjectPacket::<7>::decode_body(payload)?;
        assert_eq!(creation.index, 20047);
        assert_eq!(creation.owner, Some(OWNER));
        assert_eq!(creation.data, params.data(TARGET));
        assert_eq!(creation.position, [390, 181, 50]);
        let mut forged = creation.clone();
        forged.data[2] ^= 1;
        assert!(!replica.receive_mastery_object(&forged.message().body, 0, 10)?);
        assert!(!replica.receive_mastery_object(payload, 1, 10)?);
        assert!(replica.receive_mastery_object(payload, 0, 10)?);
        assert!(!replica.receive_mastery_object(payload, 0, 10)?);
        let mut hits = vec![];
        let mut layers = false;
        let mut t = victim();
        t.right = false;
        t.position = [480, 200, 10];
        for actor in [&mut p, &mut replica] {
            actor
                .objects
                .install_scene(OWNER, !actor.runtime.controlling, Arc::from([t]));
        }
        let interval = i32::from(params.interval);
        for dt in (0..=interval * i32::from(params.count) + 2500).step_by(10) {
            for actor in [&mut p, &mut replica] {
                let w = &mut actor.objects;
                w.advance(10 + dt, [300, 180, 0], true)?;
                if let Some(o) = w.instances.first() {
                    assert_eq!(o.position(), [490, 201, 60]);
                    assert_eq!(o.attack.as_ref().unwrap().damage, params.damage as f32);
                    layers |= o.attached.len() == 3;
                    assert!(o.excludes_target(OWNER));
                    if let Some(point) = o.kalla_contact_point(TARGET) {
                        assert!(actor.runtime.controlling);
                        assert_eq!(point.center(), o.position());
                        hits.push(dt);
                        let mut fire = w.instances.pop().unwrap();
                        packet.attacker = fire.local_identity();
                        packet.contact_x_bits = 490f32.to_bits();
                        packet.contact_remaining = [201, 60, 0, 0, 0];
                        let hp = v.runtime.hp.value;
                        let result = receive_attack_hit(
                            &packet,
                            actor,
                            &mut v,
                            &rules,
                            Some(&mut fire),
                        )?;
                        assert!(result.received && v.runtime.hp.value < hp);
                        assert!(!actor.runtime.has_kalla_contacts());
                        actor.objects.instances.push(fire);
                    }
                }
            }
        }
        assert_eq!(hits.len(), usize::from(params.count));
        for (i, dt) in hits.iter().enumerate() {
            assert!((0..10).contains(&(dt - (i as i32 + 1) * interval)));
        }
        assert!(layers);
        assert!(p.objects.instances.is_empty() && replica.objects.instances.is_empty());
    }
    Ok(())
}

/// 第四团覆盖最早创建的冥炎；目标消失后编号复用不会恢复跟随或命中。
#[test]
fn kalla_fire_stack_and_detach() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = actor(&a, false)?;
    let def = Arc::new(ObjectDefinition::load(&a, 20047)?);
    let spec = data(&mut p);
    for now in [0, 10, 20, 30] {
        p.runtime.kalla_contacts.push(Contact {
            target: TARGET,
            position: [390, 181, 50],
            right: true,
            shadow: None,
        });
        p.objects
            .create_kalla_fires(&def, &mut p.runtime, &spec, now)?;
        p.objects.advance(now, [0; 3], true)?;
    }
    assert_eq!(p.objects.instances.len(), 3);
    assert_eq!(p.objects.instances[0].motion.spawn.at, 10);
    let mut q = actor(&a, false)?;
    let other = [0x111, 33];
    q.runtime.network_identity = Some(other);
    q.objects.install_scene(other, false, Arc::from([victim()]));
    q.runtime.kalla_contacts.push(Contact {
        target: TARGET,
        position: [395, 181, 50],
        right: true,
        shadow: None,
    });
    q.objects
        .create_kalla_fires(&def, &mut q.runtime, &spec, 35)?;
    let flags = ObjectWorld::room_triggers([&p.objects, &q.objects].into_iter());
    for actor in [&mut p, &mut q] {
        actor.objects.install_trigger_scene(flags.clone());
        actor.objects.advance(35, [0; 3], true)?;
    }
    assert_eq!(q.objects.instances.len(), 1);
    assert_eq!(p.objects.instances.len(), 2);
    assert_eq!(p.objects.instances[0].motion.spawn.at, 20);
    p.objects.install_scene(OWNER, false, Arc::from([]));
    p.objects.advance(40, [0; 3], true)?;
    p.objects.install_scene(OWNER, false, Arc::from([victim()]));
    for now in (50..2500).step_by(10) {
        p.objects.advance(now, [0; 3], true)?;
        for o in &p.objects.instances {
            assert!(o.excludes_target(TARGET));
        }
    }
    assert!(p.objects.instances.is_empty());
    Ok(())
}
