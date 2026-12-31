use super::*;

/// 控制席发一次 15h，观察席收到 32 后才能按直接来源接受一次。两边的冲击波均跟随复活者。
#[test]
fn status_icon_revival_blast() -> Result<()> {
    let a = crate::test_archive()?;
    let owner = [0x111, 11];
    let create = |remote| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&a, 0, [300., 300., 0.], 0, 0, 60, 0)?;
        p.runtime.network_identity = Some(owner);
        p.objects.install_scene(owner, remote, [].into());
        p.runtime.controlling = !remote;
        p.update(0, &Default::default(), None)?;
        p.runtime.physics.axes[2].position = 48.;
        Ok(p)
    };
    let mut local = create(false)?;
    let mut remote = create(true)?;
    local.revival_blast(&a, 1, 0)?;
    let messages = local.objects.take_messages();
    assert_eq!(messages.len(), 1);
    let packet = StationaryObjectPacket::<0>::decode_body(&messages[0].body)?;
    assert_eq!(
        (packet.owner, packet.index, packet.parameter),
        (Some(owner), 48001, 1)
    );
    assert_eq!(packet.position, [300, 300, 0]);
    assert_eq!(
        remote.receive_revival_blast(&a, &packet, 1, 0)?,
        Some(false)
    );
    remote.revival_blast(&a, 1, 0)?;
    assert!(remote.objects.instances.is_empty() && remote.objects.take_messages().is_empty());
    assert_eq!(
        remote.receive_revival_blast(&a, &packet, 0, 0)?,
        Some(false)
    );
    assert_eq!(remote.receive_revival_blast(&a, &packet, 1, 0)?, Some(true));
    assert_eq!(
        remote.receive_revival_blast(&a, &packet, 1, 0)?,
        Some(false)
    );
    for p in [&mut local, &mut remote] {
        assert_eq!(p.runtime.position()[2], 0);
        p.objects.advance(10, [340, 330, 10], true)?;
        let wave = &p.objects.instances[0];
        assert_eq!(wave.network_identity(), Some(packet.identity));
        assert_eq!(wave.position(), [340, 330, 0]);
        assert_eq!(wave.attached.len(), 2);
        assert!(wave.attack_enabled);
        for t in [1999, 2000] {
            p.runtime.resources.now_ms = t;
            p.runtime.advance_defense_events(false)?;
            assert_eq!(p.runtime.damage_box_enabled, t == 2000);
        }
    }
    remote.revival_blast(&a, 1, 2000)?;
    remote.leave_room_objects(2000)?;
    // dungeon/entry.rs 的换房顺序先退出职业动作，再在新房放置时重建物件表。
    remote.objects.reset_for_room();
    assert!(!remote.objects.awaiting_revival_blast);
    Ok(())
}
