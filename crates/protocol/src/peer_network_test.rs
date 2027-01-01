/// 开战前及结算后直通，战斗内支持时钟回绕、空轮询、同局改值及更换角色。
#[cfg(all(test, debug_assertions))]
#[test]
fn pvp_delay_lifecycle() -> Result<()> {
    let ip = Ipv4Addr::LOCALHOST;
    let endpoint = SocketAddr::from((ip, 0));
    let config = PeerConfig {
        access: None,
        account: 1,
        relay: endpoint,
        nat: [endpoint; 2],
        nat_hosts: Vec::new(),
    };
    let mut network = PeerNetwork::connect(config, ip)?;
    network.select(Some(1));
    network.pvp_room = Some(1);
    network.addresses.push(PeerAddress {
        actor_id: 2,
        inner_ip: ip,
        outer_ip: ip,
        port: 0,
        account: 2,
        nat: 0,
        mtu: crate::nudp::MAX_PACKET as u32,
        stamina: 0,
    });
    let mut seats = [None; 8];
    seats[..2].copy_from_slice(&[Some(1), Some(2)]);
    network.set_members(seats)?;
    network.connections.get_mut(&1).unwrap().ready = true;
    network.set_pvp_delay(180);
    let mut packets = vec![(1, vec![1])];
    network.delay_incoming(u32::MAX - 100, &mut packets);
    assert_eq!(packets, [(1, vec![1])]);

    network.notification(crate::pvp::START, &[])?;
    network.delay_incoming(u32::MAX - 99, &mut packets);
    assert!(packets.is_empty());
    network.delay_incoming(79, &mut packets);
    assert!(packets.is_empty());
    network.delay_incoming(80, &mut packets);
    assert_eq!(packets, [(1, vec![1])]);
    network.delay_incoming(81, &mut packets);
    assert!(packets.is_empty());
    network.set_pvp_delay(0);
    packets.push((1, vec![2]));
    network.delay_incoming(82, &mut packets);
    assert_eq!(packets, [(1, vec![1]), (1, vec![2])]);

    network.set_pvp_delay(180);
    network.delay_incoming(83, &mut packets);
    assert!(packets.is_empty());
    network.notification(crate::pvp::RESULT, &[])?;
    network.delay_incoming(84, &mut packets);
    assert_eq!(packets, [(1, vec![1]), (1, vec![2])]);
    network.notification(crate::pvp::START, &[])?;
    network.delay_incoming(85, &mut packets);
    assert!(packets.is_empty());
    network.select(None);
    network.delay_incoming(265, &mut packets);
    assert!(packets.is_empty());
    Ok(())
}

/// 原场景一次收件可覆盖多次设备读取，不能将第一批聚合段提前到下一批单包之前。
#[test]
fn multiple_poll_dispatch() {
    let row = |group, slot, actor, opcode| (group, slot, actor, PeerMessage {
        kind: 2, opcode, body: Vec::new(),
    });
    let mut inbox = PeerInbox(vec![row(false, 2, 9, 4), row(true, 2, 9, 0x15)]);
    inbox.append(PeerInbox(vec![row(false, 1, 27, 7), row(true, 1, 27, 5),
        row(true, 2, 9, 0x13), row(true, 2, 9, 0x14)]));
    let actual = inbox.ordered().map(|(sender, m)| (sender, m.opcode)).collect::<Vec<_>>();
    assert_eq!(actual, [(27, 7), (9, 4), (27, 5), (9, 0x15), (9, 0x13), (9, 0x14)]);
}

/// 本机练习共享开发版的接收延迟。跨时钟回绕、改变延迟时仍只按原来顺序交付一次。
#[test]
fn incoming_delay_preserves_order_across_wrap_and_flush() {
    let mut incoming = crate::nudp::IncomingDelay::default();
    incoming.push(u32::MAX - 4, 11);
    incoming.push(0, 12);
    incoming.push(2, 13);
    assert_eq!(incoming.pop_due(4, 10), None);
    assert_eq!(incoming.pop_due(5, 10), Some(11));
    assert_eq!(incoming.pop_due(6, 20), None);
    assert_eq!(incoming.pop_due(6, 0), Some(12));
    assert_eq!(incoming.pop_due(6, 0), Some(13));
    assert!(incoming.is_empty());
}
