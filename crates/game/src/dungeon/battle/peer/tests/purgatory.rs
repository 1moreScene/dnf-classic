//! 用炼狱实际出生行核对施法、被打断、延迟通知和地图 APC 的按键消费。
use super::*;

/// 只共享只读归档和目录。各个回放重新装配实际出生行，保留独立控制权与动画。
static DATA: std::sync::LazyLock<(Archive, MapCatalog)> = std::sync::LazyLock::new(|| {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
    .unwrap();
    let maps = MapCatalog::load(&pvf).unwrap();
    (pvf, maps)
});

/// 观察席用同一份 PVF 目录建房，不复制控制席的运行中对象。
pub(super) fn maps() -> &'static MapCatalog {
    &DATA.1
}

/// 选用正式 MAP 的怪物摆放及可通行区域。
pub(super) fn fixture(
    map: u16,
    row: u8,
    level: u8,
) -> Result<(&'static Archive, Room, Battle, dnf_protocol::party::Party)> {
    let (pvf, maps) = &*DATA;
    let (room, battle, group) = placement_with_maps(pvf, maps, map, row, level)?;
    Ok((pvf, room, battle, group))
}

/// 83483D、835A5B 取各自 ETC 2 的时长，完成动画只播一次，受击不会补完施法。
#[test]
fn purgatory_casting() -> Result<()> {
    for (row, level, ritual, duration) in [
        (4, 34, Ritual::Summon, 800),
        (8, 35, Ritual::TombStoneRain, 3500),
    ] {
        let (_, _, mut battle, _) = fixture(3425, row, level)?;
        let m = &mut battle.monsters[0];
        let start = 100;
        m.switch(State::Ritual(ritual), start)?;
        assert_eq!(m.animation.clip.duration_ms(), duration);
        let requests = m
            .native
            .sounds
            .iter()
            .filter(|&&s| s == "BELIEVER_PRAY")
            .count();
        assert_eq!(requests, 1 + usize::from(ritual == Ritual::TombStoneRain));
        assert!(m.praying());
        assert_eq!(m.casting_gauge_width(), Some(0));
        for layer in [-100, 100, 200] {
            assert!(m.attached.iter().any(|(a, _)| a.layer == layer));
        }
        let half = start + duration / 2;
        m.animation.set_paused(true, half)?;
        m.animation.set_paused(false, half + 200)?;
        assert_eq!(m.casting_gauge_width(), Some(25));
        m.switch(State::Damage, half + 200)?;
        assert!(!m.praying());
        assert_eq!(m.casting_gauge_width(), None);
        assert!(m.attached.is_empty());
        assert_ne!(m.native_ai_mode.mode, 16);
        assert!(m.notification_events.drain_all().next().is_none());
        assert!(m.objects.effects.is_empty());
        assert!(m.native.shower.is_none());
        let start = half + 300;
        m.switch(State::Ritual(ritual), start)?;
        let end = start + duration;
        m.animation.advance(end - 1)?;
        m.advance_ritual_gauge(end - 1)?;
        assert_eq!(m.casting_gauge_width(), Some(49));
        assert!(m.objects.effects.is_empty());
        m.animation.advance(end)?;
        m.advance_ritual_gauge(end)?;
        m.advance_ritual_gauge(end)?;
        assert_eq!(m.casting_gauge_width(), None);
        assert_eq!(m.objects.effects.len(), 1);
        assert_eq!(
            m.objects.effects[0].follow_offset,
            Some([0, 1, m.hit_height() + 10])
        );
        m.switch(State::Waiting, end)?;
        if ritual == Ritual::TombStoneRain {
            assert_eq!(m.native_ai_mode.mode, 16);
            m.advance_native_notifications(end + 3999)?;
            assert_eq!(m.native_ai_mode.mode, 16);
            m.advance_native_notifications(end + 4000)?;
            assert_eq!(m.native_ai_mode.mode, 13);
        } else {
            assert_ne!(m.native_ai_mode.mode, 16);
        }
    }
    Ok(())
}

/// 3418 的 1400 从 MAP、AIC 和 Action.ai 进入按键，无强制发动。远端从控制端 15h 取得技能物件。
#[test]
fn purgatory_jahild() -> Result<()> {
    let (pvf, mut room, _, party) = fixture(3418, 0, 32)?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(pvf)?;
    let MapInfo::Create(info) = &mut room.start.info else {
        unreachable!()
    };
    let a = &mut info.monsters[0];
    a.monster_type = 5;
    a.monster_index = 1400;
    let load = || Battle::load_with_equipment(pvf, maps(), &room, false, 0, Some(&catalog));
    let mut selected = std::collections::BTreeSet::new();
    let mut combo = false;
    for (distance, seed) in [
        (160, 123),
        (45, 123),
        (45, 1),
        (45, 12345),
        (45, 77),
        (800, 1),
    ] {
        let mut host = load()?;
        let mut peer = load()?;
        host.install_control(11, Some(party), 0);
        peer.install_control(22, Some(party), 0);
        let mut player = actor(pvf, 11, [1429 - distance, 237, 0])?;
        player.runtime.hit_enabled = false;
        let other = actor(pvf, 22, [300, 237, 0])?;
        let a = &mut host.apcs[0].player.runtime;
        a.damage.clock = || 0;
        a.damage.random.borrow_mut().seed = seed;
        let mut skills = Vec::new();
        let mut objects = Vec::new();
        let mut attacks = Vec::new();
        for now in (0..4000).step_by(10) {
            player.runtime.resources.now_ms = now;
            peer.apcs[0].player.runtime.resources.now_ms = now;
            host.update(&mut player, &room.collision, now, &[&other])?;
            host.create_apc_objects(pvf, &room.collision, &mut player, &[&other], now)?;
            let mut msgs = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut msgs)?;
            for msg in msgs {
                if msg.opcode == USE_SKILL {
                    skills.push(UseSkillPacket::decode_body(&msg.body)?.skill);
                } else if msg.opcode == CREATE_PASSIVE_OBJECT {
                    let header = PassiveObjectHeader::decode(&msg.body)?;
                    assert_eq!(header.owner, Some(host.apcs[0].identity()));
                    objects.push(header.index);
                    assert!(!peer.receive_apc_mastery(22, &msg.body, now)?);
                    assert!(peer.receive_apc_mastery(11, &msg.body, now)?, "{objects:?}");
                    assert!(!peer.receive_apc_mastery(11, &msg.body, now)?);
                } else if msg.opcode == SET_STATE {
                    let s = SetStatePacket::decode_body(&msg.body)?;
                    if [s.network_id, s.object_id] == host.apcs[0].identity() {
                        if s.state == 8 {
                            attacks.push(s.arguments.clone());
                        }
                        assert!(peer.receive_object(
                            11,
                            ObjectMessage::State(s),
                            &room.collision
                        )?);
                    }
                }
            }
        }
        if distance == 800 {
            assert!(skills.is_empty() && objects.is_empty() && attacks.is_empty());
        }
        for (skill, index) in [(20, 20001), (32, 20018)] {
            let count = skills.iter().filter(|&&id| id == skill).count();
            assert_eq!(
                count,
                objects.iter().filter(|&&id| id == index).count(),
                "{distance} {seed} {skills:?} {objects:?}"
            );
            if count > 0 {
                selected.insert(skill);
            }
        }
        combo |= !attacks.is_empty();
    }
    assert_eq!(selected, std::collections::BTreeSet::from([20, 32]));
    assert!(combo);
    Ok(())
}

/// 传道师只设半血和目标位置。让 50ED70、原槽 3 和 835830 自行接通，核对实际的施法时长。
#[test]
fn purgatory_dark_ai() -> Result<()> {
    let (pvf, mut room, _, _) = fixture(3425, 8, 35)?;
    let script = dnf_pvf::town::dungeon::DungeonScript::load(pvf, 23)?;
    room.monster_difficulty = MonsterDifficulty::new(&script, 0)?;
    let mut host = Battle::load(pvf, maps(), &room, false, 0)?;
    host.install_control(11, None, 0);
    let m = &mut host.monsters[0];
    m.hp = m.max_hp() / 2;
    let mut local = actor(pvf, 11, m.position())?;
    local.runtime.hit_enabled = false;
    local.runtime.damage.random.borrow_mut().seed = 17;
    let mut start = None;
    for now in (0..120000).step_by(20) {
        let [x, y, _] = host.monsters[0].position();
        local.runtime.physics.axes[0].position = (x + if x < 300 { 80 } else { -80 }) as f32;
        local.runtime.physics.axes[1].position = (y + 50) as f32;
        local.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[])?;
        let m = &host.monsters[0];
        if m.casting_gauge_width().is_some() && start.is_none() {
            assert!(m.low_health_condition());
            assert_eq!(m.state, State::Ritual(Ritual::TombStoneRain));
            start = Some(now);
        }
        if m.objects.instances.iter().any(|o| o.definition.index == 20014) {
            assert_eq!(start, Some(now - 3500));
            return Ok(());
        }
    }
    anyhow::bail!("暗之传道师没有自然完成施法，首次读条为 {start:?}")
}

/// 649280 从雨区时钟投下墓碑。主人的命中停顿不影响它，观察席只接收实际创建并自行结束。
#[test]
fn purgatory_rain() -> Result<()> {
    let (pvf, room, mut host, party) = fixture(3425, 8, 35)?;
    let mut peer = Battle::load(pvf, maps(), &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    peer.install_control(22, Some(party), 0);
    let m = &mut host.monsters[0];
    let [x, y, _] = m.position();
    let mut local = actor(pvf, 11, [x - 40, y, 0])?;
    let mut other = actor(pvf, 22, [x - 210, y, 0])?;
    local.runtime.hit_enabled = false;
    other.runtime.hit_enabled = false;
    m.switch(State::Ritual(Ritual::TombStoneRain), 0)?;
    let owner = m.identity();
    let map = &room.collision;
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
    let end = m.animation.clip.duration_ms() + 1;
    host.update(&mut local, map, end, &[&other])?;
    let p = StationaryObjectPacket::<0>::decode_body(&host.summons.created[0].body)?;
    assert_eq!(p.index, 20014);
    assert!(peer.receive_tombstone(11, &p, end)?);
    assert!(peer.receive_object(
        11,
        ObjectMessage::State(host.monsters[0].state_packet()),
        map
    )?);
    assert_eq!(peer.monsters[0].native_ai_mode.mode, 16);
    host.monsters[0].pause_object(3100, end)?;
    let mut count = 0;
    for delay in (0..=3000).step_by(125) {
        let now = end + delay;
        host.summons.created.clear();
        host.update(&mut local, map, now, &[&other])?;
        assert!(host.monsters[0].animation.is_paused());
        for msg in &host.summons.created {
            let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
            assert_eq!(p.index, 20015);
            assert!(peer.receive_tombstone(11, &p, now)?);
            let o = peer.monsters[0].objects.instances.last().unwrap();
            assert_eq!(p.owner, Some(owner));
            assert!(!o.locally_controlled());
            assert_eq!(o.level, 10);
            count += 1;
        }
        peer.update(&mut other, map, now, &[&local])?;
        assert!(peer.summons.created.is_empty());
        for battle in [&host, &peer] {
            assert_eq!(battle.monsters[0].native.shower.is_some(), delay < 3000);
        }
    }
    assert!((1..=25).contains(&count));
    Ok(())
}
