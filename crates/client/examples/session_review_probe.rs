//! 只在隔离对象中交错触发本机 HP 请求、接收及详情重装，供 Python 与原指令比较。
use anyhow::{Context, Result};
use dnf_client::active_character::ActiveCharacter;
use dnf_game::{
    character::attribute_record::AttributeRecord,
    combat::{character_hit::receive_initial_character_hit, damage::DamageRules},
    jobs::swordman::runtime::SwordmanCharacter,
};
use dnf_protocol::{
    Character,
    peer::{HitPacket, HpPacket, SET_HP},
    player::{CharacterDetails, CharacterStats},
};
use serde_json::{Value, json};

/// 以两个本机端口重现同一轮重复回包和跨端口应答已入队、轮询晚于超时的情况。
fn nat_timing() -> Result<u8> {
    use dnf_protocol::peer_network::{PeerConfig, PeerNetwork};
    use std::{
        net::{Ipv4Addr, TcpListener, UdpSocket},
        time::{Duration, Instant},
    };
    let ip = Ipv4Addr::LOCALHOST;
    let primary = UdpSocket::bind((ip, 0))?;
    let secondary = UdpSocket::bind((ip, 0))?;
    let relay = TcpListener::bind((ip, 0))?;
    let nat = [primary.local_addr()?, secondary.local_addr()?];
    let mut network = PeerNetwork::connect(
        PeerConfig {
            access: None,
            account: 1,
            relay: relay.local_addr()?,
            nat,
            nat_hosts: vec![nat],
        },
        ip,
    )?;
    let mut reply = vec![2];
    reply.extend(u32::from(Ipv4Addr::new(192, 0, 2, 1)).to_le_bytes());
    reply.extend(9000_u16.to_le_bytes());
    for (now, socket, request) in [(0, &primary, 1), (1, &secondary, 1), (2, &primary, 5)] {
        socket.set_read_timeout(Some(Duration::from_secs(2)))?;
        network.poll(now)?;
        let mut bytes = [0; 16];
        let (size, source) = socket.recv_from(&mut bytes)?;
        anyhow::ensure!(
            bytes[..size] == [request] && source == network.local_addr()?,
            "unexpected NAT stage"
        );
        if now == 0 {
            primary.send_to(&reply, source)?;
            primary.send_to(&reply, source)?;
        } else {
            secondary.send_to(&reply, source)?;
        }
    }
    let started = Instant::now();
    loop {
        network.poll(503 + started.elapsed().as_millis() as u32)?;
        if let Some(body) = network.registration() {
            return Ok(body[0]);
        }
        anyhow::ensure!(
            started.elapsed() < Duration::from_secs(15),
            "missing NAT registration"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// 同账号同端点换角色时验证队列归属，重复通知则必须保留原有队列。
fn transport() -> Result<Value> {
    use dnf_protocol::{
        nudp::{Block, NUDPCore, PeerMessage},
        peer_network::{PARTY_IPINFO, PeerAddress, PeerConfig, PeerNetwork},
    };
    use std::net::{Ipv4Addr, TcpListener, UdpSocket};
    let ip = Ipv4Addr::LOCALHOST;
    let first = UdpSocket::bind((ip, 0))?;
    let second = UdpSocket::bind((ip, 0))?;
    let relay = TcpListener::bind((ip, 0))?;
    let nat = [first.local_addr()?, second.local_addr()?];
    let config = PeerConfig {
        access: None,
        account: 1,
        relay: relay.local_addr()?,
        nat,
        nat_hosts: vec![nat],
    };
    let mut network = PeerNetwork::connect(config, ip)?;
    network.select(Some(1));
    let socket = UdpSocket::bind((ip, 0))?;
    let peer = PeerAddress {
        actor_id: 2,
        inner_ip: ip,
        outer_ip: ip,
        port: socket.local_addr()?.port(),
        account: 2,
        nat: 1,
        mtu: 1024,
        stamina: 100,
    };
    let mut next = peer.clone();
    next.actor_id = 3;
    let addresses = PeerAddress::body(&[peer, next])?;
    network.notification(PARTY_IPINFO, &addresses)?;
    let mut slots = [None; 8];
    slots[..2].copy_from_slice(&[Some(1), Some(2)]);
    network.set_members(slots)?;
    let ready = PeerMessage {
        kind: 0,
        opcode: 0,
        body: vec![1, 1, 0],
    };
    let packet = Block::Data {
        reliable: false,
        sequence: 0,
        sender: 1,
        tag: 0,
        payload: ready.encode(),
    }
    .encode()?;
    socket.send_to(&packet, network.local_addr()?)?;
    network.poll(1)?;
    network.notification(PARTY_IPINFO, &addresses)?;
    let repeated = network.inspect();
    slots[1] = Some(3);
    network.set_members(slots)?;
    let replaced = network.inspect();
    slots[2] = Some(3);
    let duplicate = network.set_members(slots).is_err();
    let mut core = NUDPCore::new(0)?;
    core.register(1)?;
    core.receive(1, &packet)?;
    core.register(1)?;
    let stale = core.drain().count();
    let empty = core.send(1, &[], true, 0).is_err();
    Ok(
        json!({"repeated":repeated,"replaced":replaced,"duplicate":duplicate,"stale":stale,"empty":empty}),
    )
}

/// 观察活动技能是否实际拥有输入记录、指令句柄及已启用的键，不改变按键状态。
fn skill_state(actor: &ActiveCharacter, index: i32) -> Value {
    let runtime = &actor.swordman.runtime;
    let skill = &runtime.skills.skills[&index];
    json!({"level":skill.level, "listed":runtime.skill_input.entries.contains(&Some(index)),
        "bindings":skill.command_bindings.commands,"total":runtime.checker.commands.len(),
        "enabled":skill.command_bindings.commands.iter().any(|&id|runtime.checker.commands[id].enabled)})
}

/// 对照相同值、越界值、致死值和不同身份，同时确认无效命中不会先修改本体再报错。
fn main() -> Result<()> {
    let archive =
        dnf_pvf::Archive::open("dnf-client/Script.pvf", &dnf_pvf::KeyMaterial::default())?;
    let (_, document) = dnf_pvf::character::Document::for_job(&archive, 0)?;
    let character = Character {
        slot: 0,
        name: String::new(),
        job: 0,
        growth: 0,
        level: 1,
        pvp_grade: 0,
        appearance: vec![],
    };
    let mut details = CharacterDetails {
        actor_id: 9,
        experience: 0,
        stats: CharacterStats::new(AttributeRecord::for_level(&document, 1, 0)?.wire(100))?,
        equipment: vec![],
        skills: vec![],
        creature_level: 0,
        extensions: [0; 3],
    };
    let mut actor = ActiveCharacter::enter(&archive, &character, &details, 0)?;
    let mut hp = Vec::new();
    let max = actor.status().attributes.integer("[hp max]")?;
    for (id, requested) in [(9, 80), (9, 100), (9, max + 1), (10, 90), (9, 0)] {
        actor.swordman.runtime.hp = dnf_game::character::hp::initial_hp(actor.status().attributes)?;
        actor
            .swordman
            .runtime
            .attributes
            .set_base("[hp regen speed]", 0)?;
        actor
            .swordman
            .runtime
            .attributes
            .set_base("[mp regen speed]", 0)?;
        actor.swordman.runtime.request_hp(100, false)?;
        let before = actor.swordman.runtime.hp;
        let packet = HpPacket {
            identity: [0x111, id],
            requested,
            decrease: 100 - requested,
        };
        let accepted = actor.receive(SET_HP, &packet.encode_body())?;
        let after = actor.swordman.runtime.hp;
        actor.update(actor.swordman.runtime.resources.now_ms.wrapping_add(1001))?;
        hp.push(
            json!({"max":max,"before":before,"after":after,"accepted":accepted,
            "packet":packet,"sent":actor.drain_notifications()}),
        );
    }
    let mut actor = ActiveCharacter::enter(&archive, &character, &details, 0)?;
    let mut skills = Vec::new();
    for index in [169, 1] {
        let mut trace = vec![skill_state(&actor, index)];
        for level in [1, 2, 0, 1] {
            details.skills = if level == 0 {
                vec![]
            } else {
                vec![[index as u8, level]]
            };
            actor.install_details(&archive, &character, &details)?;
            trace.push(skill_state(&actor, index));
        }
        skills.push(trace);
    }
    details.skills = vec![[1, 1], [169, 2]];
    let mut body = details.body()?;
    let second = body.len() - 6;
    body[second] = 1;
    details.skills[1][0] = 1;
    let duplicate_skill = [
        details.body().is_err(),
        CharacterDetails::parse(&body).is_err(),
        actor
            .install_details(&archive, &character, &details)
            .is_err(),
    ];
    let mut target = SwordmanCharacter::load_initial(&archive, [0.; 3], 0, 0)?;
    let source = actor
        .swordman
        .runtime
        .network_identity
        .context("identity")?;
    let dest = [source[0], source[1] + 1];
    target.runtime.network_identity = Some(dest);
    let rules = DamageRules::load(&archive)?;
    let mut hits = Vec::new();
    for (attacker, victim) in [(dest, source), (source, source), (dest, dest)] {
        let packet = HitPacket {
            attacker,
            target: victim,
            contact_x_bits: 0,
            contact_remaining: [0; 5],
            random_seed: 0,
            stuck: false,
        };
        let result =
            receive_initial_character_hit(&packet, &mut actor.swordman, &mut target, &rules);
        hits.push(json!({"accepted":result.as_ref().is_ok_and(|r|r.received),
            "error":result.err().map(|e|e.to_string()),"outputs":target.runtime.hp_outputs.len(),
            "paused":actor.swordman.runtime.hit_pause.is_some()}));
    }
    println!(
        "{}",
        json!({"hp":hp,"skills":skills,"duplicate_skill":duplicate_skill,"hits":hits,"network":transport()?,"nat":nat_timing()?})
    );
    Ok(())
}
