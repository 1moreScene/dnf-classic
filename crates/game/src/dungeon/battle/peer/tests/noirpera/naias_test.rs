//! 用冰奈斯自身的 MAP 行和 MOB 回放。诺伊佩拉的 1061 是另一种生物。
use super::*;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, StationaryObjectPacket};
#[path = "monster_gas_test.rs"]
mod monster_gas;

/// 7001 第二行登记普通冰奈斯。两端加载同一 MAP，控制者为第一席。
fn water_fixture(
    right: bool,
) -> Result<(
    Archive,
    Room,
    Battle,
    Battle,
    PlayerCharacter,
    PlayerCharacter,
)> {
    let (pvf, room, mut host, party) = placement_fixture(7001, 1, 35)?;
    let mut peer = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    peer.install_control(22, Some(party), 0);
    for b in [&mut host, &mut peer] {
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, 600);
        m.set_master(Some(11), 0);
        m.right = right;
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
    }
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [x + if right { 145 } else { -145 }, y, 0])?;
    // 原图的树与墙体会让 +B8 拒绝原地生成。用角色足迹找到真实可站立的目标位置。
    let foot = local.runtime.collision_footprint();
    let pos = room.collision.release_position(foot, 0, [x, y, 0], 200);
    for (axis, value) in local.runtime.physics.axes.iter_mut().zip(pos) {
        axis.position = value as f32;
    }
    super::prepare_receiver(&mut local)?;
    local
        .runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    let remote = actor(&pvf, 22, [x + 380, y, 0])?;
    Ok((pvf, room, host, peer, local, remote))
}

/// 原槽一只在第零帧之后产生一份 15h，观察席按施法者身份接收，攻击实际造成角色扣血。
#[test]
fn noirpera_naias_wave_peer_contact() -> Result<()> {
    for right in [false, true] {
        let (_pvf, room, mut host, mut peer, mut p, remote) = water_fixture(right)?;
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            m.switch(
                State::Attack(m.data.attack_slot(1).context("Casting.ani")?),
                0,
            )?;
        }
        let hp = p.runtime.hp.value;
        let mut wave = None;
        let mut impact = false;
        for now in (0..=2700).step_by(10) {
            p.update(now, &Default::default(), Some(&room.collision))?;
            host.monsters[0].next_attack = i32::MAX;
            host.update(&mut p, &room.collision, now, &[&remote])?;
            for message in std::mem::take(&mut host.summons.created)
                .into_iter()
                .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            {
                let packet = StationaryObjectPacket::<0>::decode_body(&message.body)?;
                assert!(wave.is_none());
                assert!(now > 0);
                assert_eq!(
                    (packet.index, packet.parameter, packet.direction),
                    (30094, 1, right.into())
                );
                let [x, y, _] = p.runtime.position();
                assert_eq!(packet.position.map(i32::from), [x, y, 0]);
                assert_eq!(peer.receive_naias(22, &packet, now)?, Some(false));
                let mut bad = packet.clone();
                bad.parameter = 0;
                assert_eq!(peer.receive_naias(11, &bad, now)?, Some(false));
                assert_eq!(peer.receive_naias(11, &packet, now)?, Some(true));
                assert_eq!(peer.receive_naias(11, &packet, now)?, Some(false));
                bad = packet.clone();
                bad.identity[1] += 1;
                assert_eq!(peer.receive_naias(11, &bad, now)?, Some(false));
                wave = Some(packet.identity);
            }
            impact |= host
                .hits
                .iter()
                .any(|h| Some(h.attacker) == wave && h.target == [0x111, 11]);
        }
        assert!(wave.is_some(), "missing IceWaveUp");
        assert!(
            impact && p.runtime.hp.value < hp,
            "no original 13h impact, hp={} impact={impact}",
            p.runtime.hp.value
        );
        assert!(
            host.monsters[0]
                .objects
                .instances
                .iter()
                .all(|o| o.peer_id != wave || o.dead)
        );
        let sounds = host.take_object_audio();
        for tag in [
            "WATERSOUL_01_LOOP",
            "WATERSOUL_CREATE",
            "WATERSOUL_ATK_2_READY",
        ] {
            assert_eq!(sounds.iter().filter(|s| s.3 == Some(tag)).count(), 1);
        }
        host.monsters[0].confirm_death()?;
        assert!(
            host.take_object_audio()
                .iter()
                .any(|s| s.2 == 16 && s.3.is_none())
        );
    }
    Ok(())
}

/// 不指定攻击槽或帧，核实原 attack kind 真能选中普通版的远程攻击。
#[test]
fn noirpera_naias_natural() -> Result<()> {
    let (_, room, mut host, _, mut p, _) = water_fixture(true)?;
    host.install_control(11, None, 0);
    let mut slots = Vec::new();
    for now in (0..=30000).step_by(20) {
        let [x, y, _] = host.monsters[0].position();
        p.runtime.physics.axes[0].position = (x + 155) as f32;
        p.runtime.physics.axes[1].position = y as f32;
        p.update(now, &Default::default(), Some(&room.collision))?;
        host.update(&mut p, &room.collision, now, &[])?;
        let m = &host.monsters[0];
        if let State::Attack(k) = m.state {
            let s = m.data.skills[k].index;
            if slots.last() != Some(&s) {
                slots.push(s);
            }
        }
        if m.objects
            .instances
            .iter()
            .any(|o| o.definition.index == 30094)
        {
            return Ok(());
        }
    }
    anyhow::bail!(
        "no natural IceWaveUp, slots={slots:?}, target={:?}",
        host.monsters[0].control.target
    )
}

/// 824350 对照所有原条件，冰冻气体只通过共用无 PTL 队列交付一次。
#[test]
fn noirpera_naias_counter_original() -> Result<()> {
    let (_, room, mut host, mut peer, mut p, remote) = water_fixture(true)?;
    let evidence: serde_json::Value = serde_json::from_slice(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/naias.json"
    )))?;
    let m = &mut host.monsters[0];
    for row in evidence["execution"]["hits"].as_array().unwrap() {
        if row["active"] == 0 {
            continue;
        }
        m.objects.native_children.clear();
        m.naias_counter(row["same"] == 1, row["control"] == 1, || {
            row["roll"].as_u64().unwrap() as u32
        });
        assert_eq!(
            m.objects.native_children.len(),
            row["objects"].as_array().unwrap().len(),
            "{row}"
        );
    }
    m.naias_counter(true, true, || 4);
    let mut pos = m.position();
    pos[2] += m.hit_height() / 2;
    host.update(&mut p, &room.collision, 0, &[&remote])?;
    let packet = StationaryObjectPacket::<0>::decode_body(
        &host.summons.created.first().context("missing gas")?.body,
    )?;
    assert_eq!(
        (
            packet.index,
            packet.parameter,
            packet.position.map(i32::from)
        ),
        (48023, 10, pos)
    );
    assert_eq!(peer.receive_naias(11, &packet, 0)?, Some(true));
    assert_eq!(peer.receive_naias(11, &packet, 0)?, Some(false));
    Ok(())
}

/// 控制席在远端目标位置创建，受体席按 15、13 顺序回放。目标移动后也不能把冰波改绑本机。
#[test]
fn noirpera_naias_observer_impact() -> Result<()> {
    let (_, room, mut host, mut peer, mut victim, mut controller) = water_fixture(true)?;
    std::mem::swap(
        &mut victim.runtime.network_identity,
        &mut controller.runtime.network_identity,
    );
    for b in [&mut host, &mut peer] {
        let m = &mut b.monsters[0];
        m.control.target = Some(crate::action::Key::Character([0x111, 22]));
        m.switch(State::Attack(m.data.attack_slot(1).unwrap()), 0)?;
    }
    let map = &room.collision;
    let initial = victim.runtime.hp.value;
    for now in (0..=2000).step_by(10) {
        victim.update(now, &Default::default(), Some(map))?;
        host.update(&mut controller, map, now, &[&victim])?;
        for msg in std::mem::take(&mut host.summons.created) {
            let obj = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
            assert_eq!(peer.receive_naias(11, &obj, now)?, Some(true));
        }
        if let Some(p) = host.hits.iter().find(|h| h.target == [0x111, 22]) {
            assert_eq!(victim.runtime.hp.value, initial);
            assert_eq!(
                peer.receive_native_contact(22, p, &mut victim, map, now)?,
                Some(false)
            );
            assert_eq!(
                peer.receive_native_contact(11, p, &mut victim, map, now)?,
                Some(true)
            );
            assert!(victim.runtime.hp.value < initial);
            return Ok(());
        }
    }
    anyhow::bail!("remote target never hit")
}
