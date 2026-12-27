//! 用副本的正式怪物判交和伤害回执核对杰克爆弹。保留角色、火球、爆炸各自的命中历史。
use super::*;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, SET_PARTICLE, SetParticlePacket, StationaryObjectPacket,
};

/// 从快捷栏按住到满蓄，23008 的首次接触产生 23016，独立爆炸命中再由 14h 同步怪物血量。
#[test]
fn mage_jol_monster_damage() -> Result<()> {
    let (pvf, room, mut battle, group) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut observer = Battle::load(&pvf, &maps, &room, false, 0)?;
    battle.install_control(11, Some(group.clone()), 0);
    observer.install_control(22, Some(group), 0);
    for b in [&mut battle, &mut observer] {
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.next_think = i32::MAX;
        m.animation.advance(0)?;
    }
    let target = battle.monsters[0].identity();
    let [x, y, _] = battle.monsters[0].position();
    let other = actor(&pvf, 22, [x + 400, y, 0])?;
    let owner = [0x111, 11];
    let mut p = PlayerCharacter::load_job(&pvf, 3, [(x - 180) as f32, y as f32, 0.], 4, 0, 60, 1)?;
    p.runtime.network_identity = Some(owner);
    p.runtime.resources.facing = MovementDirection::Right;
    p.runtime.damage.clock = || 0;
    p.runtime.attributes.weapon_attack[1].base = 321;
    p.refresh_attributes()?;
    p.objects.install_scene(owner, false, Arc::from([]));
    p.install_skills(&pvf, &[[15, 20]])?;
    let entries = &mut p.runtime.skill_input.entries;
    let slot = entries
        .iter()
        .position(|v| *v == Some(15))
        .context("杰克爆弹未装入")?;
    entries.swap(slot, 0);
    let mut devices = crate::input::BindingInputContext::default();
    let mut projectile = None;
    let mut explosion = None;
    let mut flight = false;
    let mut contacts = vec![];
    for now in (10..=4000).step_by(10) {
        let b = &mut p.skill_environment.bindings;
        devices.primary.set_key(b.shortcuts[0], now < 1600);
        let held = b.sample(&mut devices, &mut p.runtime, true);
        p.update(now, &held, None)?;
        p.apply_local_notifications()?;
        let mut out = vec![];
        p.objects.publish_creations(0, &mut out)?;
        out.extend(p.objects.take_messages());
        let before = battle.monsters[0].hp;
        battle.update(&mut p, &room.collision, now, &[&other])?;
        out.extend(p.objects.take_messages());
        for msg in out {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT if projectile.is_none() => {
                    let launch = StationaryObjectPacket::<6>::decode_body(&msg.body)?;
                    assert_eq!((launch.index, launch.owner), (23008, Some(owner)));
                    assert_eq!(launch.data[..2], 1000u16.to_le_bytes());
                    projectile = Some(launch.identity);
                }
                SET_PARTICLE => {
                    let packet = SetParticlePacket::decode_body(&msg.body)?;
                    assert_eq!(Some(packet.identity), projectile);
                    flight = true;
                }
                CREATE_PASSIVE_OBJECT => {
                    let child = StationaryObjectPacket::<4>::decode_body(&msg.body)?;
                    assert!(flight && explosion.is_none());
                    assert_eq!((child.index, child.owner), (23016, Some(owner)));
                    assert_eq!((child.parameter, child.data), (32, [82, 0, 94, 1]));
                    explosion = Some(child.identity);
                }
                _ => {}
            }
        }
        for hit in std::mem::take(&mut battle.hits) {
            let hit = HitPacket::decode_body(&hit.encode_body())?;
            if hit.target != target {
                continue;
            }
            assert!(!hit.stuck);
            contacts.push(hit.attacker);
            if contacts.len() == 1 {
                assert_eq!(Some(hit.attacker), projectile);
                assert!(flight && explosion.is_some());
                assert_eq!(battle.monsters[0].hp, before);
            } else {
                assert_eq!(Some(hit.attacker), explosion);
                assert_eq!(contacts.len(), 2);
            }
        }
        for report in battle.monsters[0].take_damage_reports() {
            let packet = HpDamagePacket::decode_body(&report.message().body)?;
            if packet.applied <= 0 {
                continue;
            }
            assert_eq!(contacts.len(), 2);
            assert!(packet.damage > 0 && battle.monsters[0].hp < before);
            assert_eq!(observer.monsters[0].hp, before);
            assert!(!observer.receive_damage(22, packet, &room.collision)?);
            assert!(observer.receive_damage(11, packet, &room.collision)?);
            assert_eq!(observer.monsters[0].hp, battle.monsters[0].hp);
            return Ok(());
        }
    }
    anyhow::bail!(
        "杰克爆弹未结算：23008={projectile:?} 运动={flight} 23016={explosion:?} 13h={contacts:?}"
    )
}
