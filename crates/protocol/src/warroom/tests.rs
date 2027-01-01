//! 用独立写出的字节检查偏移、字段宽度和八席 NUDP 连接。
use super::*;
use crate::{
    party,
    peer_network::{PARTY_IPINFO, PeerAddress, PeerConfig, PeerNetwork},
};
use std::net::{Ipv4Addr, SocketAddr};

/// 单独构造带空席和锁定席的房间，房号与角色号有意不同。
fn room() -> WarRoomInfo {
    let mut seats = [Seat {
        state: OPEN,
        actor: u16::MAX,
    }; 8];
    seats[1] = Seat {
        state: 2,
        actor: 0x1234,
    };
    seats[2].state = CLOSED;
    WarRoomInfo {
        room: 2000,
        dungeon_kind: 0,
        level_separation: 0,
        list_index: 1,
        state: WAIT,
        map: 45000,
        seats,
    }
}

/// 9B572C、57AB92、4DEA38 和 9B61DA，固定正文后仅允许零填充。
#[test]
fn commands_and_invitations() -> Result<()> {
    for (cmd, opcode, body) in [
        (Command::Enter(2000), 93, vec![208, 7]),
        (Command::Seat(7, 1), 94, vec![7, 1]),
        (Command::Seat(7, OPEN), 94, vec![7, 255]),
        (Command::Die(OPEN), 95, vec![255]),
        (Command::Quick, 101, vec![1]),
    ] {
        let mut f = cmd.frame()?;
        assert_eq!((f.kind, f.opcode, &f.body), (1, opcode, &body));
        f.body.resize(16, 0);
        assert_eq!(Command::parse(&f)?, cmd);
        f.body[15] = 1;
        assert!(Command::parse(&f).is_err());
    }
    for (opcode, body) in [
        (93, vec![1]),
        (94, vec![8, 1]),
        (94, vec![7, 3]),
        (95, vec![8]),
        (101, vec![0]),
    ] {
        assert!(
            Command::parse(&Frame {
                kind: 1,
                opcode,
                body
            })
            .is_err()
        );
    }
    for (cmd, opcode) in [
        (party::Command::InviteWar(0x1234), 10),
        (party::Command::AcceptWar(0x1234), 11),
    ] {
        let f = cmd.frame();
        assert_eq!(f.opcode, opcode);
        assert_eq!(f.body, [0x34, 0x12, 3, 0, 0, 0, 0]);
        assert_eq!(party::Command::parse(&f)?.frame().body, f.body);
        let invitation = party::Invitation::parse(&f.body)?;
        assert!(invitation.war && !invitation.pvp);
        assert_eq!(invitation.body(), f.body);
    }
    Ok(())
}

/// 87 恢复档位偏移，89 批量移席。房号、档位或成员不合法时保留旧目录。
#[test]
fn directory_updates_are_atomic() -> Result<()> {
    let v = room();
    let mut f = Notification::Rooms(vec![v.clone()]).frame()?;
    assert_eq!(
        &f.body[..19],
        &[
            1, 0, 208, 7, 0, 2, 1, 0, 200, 175, 255, 255, 255, 2, 52, 18, 254, 255, 255
        ]
    );
    let mut d = Directory::default();
    d.apply(Notification::parse(&f)?)?;
    f.body[5] = 1;
    assert!(Notification::parse(&f).is_err());
    let empty = v.seats[0];
    let person = v.seats[1];
    d.apply(Notification::Seats(2000, vec![(7, person), (1, empty)]))?;
    let before = d.rooms.clone();
    for bad in [
        Notification::Seats(2000, vec![(7, empty), (7, person)]),
        Notification::Seats(2000, vec![(1, person)]),
        Notification::States(vec![(2000, READY), (1234, READY_LOCK)]),
        Notification::States(vec![(2000, 6)]),
        Notification::Rooms(vec![v.clone(), v.clone()]),
        Notification::Rooms(vec![
            v.clone(),
            WarRoomInfo {
                room: 2001,
                ..v.clone()
            },
        ]),
    ] {
        assert!(d.apply(bad).is_err());
        assert_eq!(d.rooms, before);
    }
    assert_eq!(d.find(person.actor).unwrap().seat(person.actor), Some(7));
    Ok(())
}

/// 93 的拾取者变长后缀、95 的席位和攻击者、96 的顺序均从独立正文恢复。
#[test]
fn settlement_packets() -> Result<()> {
    for (opcode, body, n) in [
        (
            92,
            vec![
                7, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 5, 0, 0, 0, 6, 0, 0, 0,
            ],
            Notification::Result(WarRoomResult {
                finish_point: 7,
                sp: 1,
                original: 2,
                avatar: 3,
                premium: 4,
                channel: 5,
                member: 6,
            }),
        ),
        (
            93,
            vec![2, 0, 1, 0],
            Notification::GetItem {
                uid: 2,
                actor: 1,
                gain: None,
            },
        ),
        (
            93,
            vec![2, 0, 1, 0, 3, 0],
            Notification::GetItem {
                uid: 2,
                actor: 1,
                gain: Some(Gain::Slot(3)),
            },
        ),
        (
            93,
            vec![2, 0, 1, 0, 3, 0, 1, 0],
            Notification::GetItem {
                uid: 2,
                actor: 1,
                gain: Some(Gain::Gold(65539)),
            },
        ),
        (94, vec![7, 2, 1], Notification::Kc(7, 258)),
        (
            95,
            vec![7, 0, 0, 2, 1, 52, 18],
            Notification::Death {
                seat: 7,
                live: 0,
                coin: 0,
                kp: 258,
                attacker: 0x1234,
            },
        ),
        (
            96,
            vec![2, 7, 3, 0, 1, 0, 1, 99, 0, 0, 0],
            Notification::Fp(vec![(7, 65539), (1, 99)]),
        ),
    ] {
        assert_eq!(n.frame()?.body, body);
        let mut f = Frame {
            kind: 0,
            opcode,
            body,
        };
        assert_eq!(Notification::parse(&f)?, n);
        f.body.pop();
        assert!(Notification::parse(&f).is_err());
    }
    Ok(())
}

/// 频道地址可以先于本人席位。进入第八席、退房和再选角色应同步变更 NUDP。
#[test]
fn udp_last_seat() -> Result<()> {
    let ip = Ipv4Addr::LOCALHOST;
    let addr = SocketAddr::from((ip, 3434));
    let mut net = PeerNetwork::connect(
        PeerConfig {
            access: None,
            account: 1,
            relay: addr,
            nat: [addr; 2],
            nat_hosts: vec![],
        },
        ip,
    )?;
    net.select(Some(10));
    net.notification(87, &Notification::Rooms(vec![room()]).frame()?.body)?;
    net.notification(
        PARTY_IPINFO,
        &PeerAddress::body(&[PeerAddress {
            actor_id: 0x1234,
            inner_ip: ip,
            outer_ip: ip,
            port: 3435,
            account: 2,
            nat: 1,
            mtu: 1400,
            stamina: 100,
        }])?,
    )?;
    assert!(!net.in_war_room());
    net.notification(
        89,
        &Notification::Seats(
            2000,
            vec![(
                7,
                Seat {
                    state: 0,
                    actor: 10,
                },
            )],
        )
        .frame()?
        .body,
    )?;
    assert!(net.in_war_room());
    assert_eq!(net.inspect()["local_slot"], 7);
    assert_eq!(net.inspect()["peers"][0]["slot"], 1);
    net.notification(
        89,
        &Notification::Seats(2000, vec![(7, room().seats[0])])
            .frame()?
            .body,
    )?;
    assert!(net.inspect()["local_slot"].is_null());
    net.select(None);
    assert!(!net.in_war_room());
    Ok(())
}

/// 两个回环套接字从 87 接收名册并在 89 入座。通过真实路由握手后从第八席发给第二席，退房后不再交付。
#[test]
fn warroom_udp_delivery() -> Result<()> {
    let ip = Ipv4Addr::LOCALHOST;
    let nat = std::net::UdpSocket::bind((ip, 0))?;
    let addr = nat.local_addr()?;
    let connect = |account| {
        PeerNetwork::connect(
            PeerConfig {
                access: None,
                account,
                relay: addr,
                nat: [addr; 2],
                nat_hosts: vec![],
            },
            ip,
        )
    };
    let (mut a, mut b) = (connect(1)?, connect(2)?);
    a.select(Some(0x1234));
    b.select(Some(10));
    let mut addresses = vec![];
    for (actor_id, account, peer) in [(0x1234, 1, &a), (10, 2, &b)] {
        addresses.push(PeerAddress {
            actor_id,
            account,
            inner_ip: ip,
            outer_ip: ip,
            port: peer.local_addr()?.port(),
            nat: 1,
            mtu: 1400,
            stamina: 100,
        });
    }
    for p in [&mut a, &mut b] {
        p.notification(87, &Notification::Rooms(vec![room()]).frame()?.body)?;
        p.notification(PARTY_IPINFO, &PeerAddress::body(&addresses)?)?;
        p.notification(
            89,
            &Notification::Seats(
                2000,
                vec![(
                    7,
                    Seat {
                        state: 1,
                        actor: 10,
                    },
                )],
            )
            .frame()?
            .body,
        )?;
    }
    let mut now = 0;
    while !(a.party_ready() && b.party_ready()) && now < 5000 {
        a.poll(now)?;
        b.poll(now)?;
        now += 16;
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(
        a.party_ready() && b.party_ready(),
        "{:?} {:?}",
        a.inspect(),
        b.inspect()
    );
    let packet = crate::peer::UseItemPacket {
        identity: [0, 10],
        item: 1,
        time: now,
    }
    .message();
    b.broadcast(&packet, now)?;
    let mut got = Vec::new();
    for _ in 0..60 {
        now += 16;
        b.poll(now)?;
        got.extend(a.poll(now)?);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(got, vec![(10, packet.clone())]);
    for p in [&mut a, &mut b] {
        p.notification(
            89,
            &Notification::Seats(2000, vec![(7, room().seats[0])])
                .frame()?
                .body,
        )?;
    }
    b.broadcast(&packet, now)?;
    b.poll(now + 100)?;
    assert!(a.poll(now + 100)?.is_empty());
    Ok(())
}
