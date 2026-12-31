//! 使用真实频道、UDP 和 TCP 中继验证活动角色状态；仅连接 Python 提供的隔离测试服务。
use anyhow::{Context, Result, ensure};
use dnf_client::{
    active_character::ActiveCharacter, assets::Assets, canvas::Canvas, font::Font, game_ui::GameUi,
    scene::Scene,
};
use dnf_protocol::{
    Client,
    peer_network::{PeerAddress, PeerNetwork},
};
use serde_json::json;
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// 两个已认证账号建立原生对等会话，接收侧按目标身份更新同一活动对象。
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let address = dnf_protocol::tls::ChannelTarget::explicit(
        args.first().context("isolated server missing")?.clone()
    );
    let relay_only = args.get(1).is_some_and(|mode| mode.starts_with("relay"));
    let mut assets = Assets::open(Path::new("dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    for manifest in [
        "town-resources.json",
        "town-object-resources.json",
        "town-player-resources.json",
    ] {
        assets.mount(manifest)?;
    }
    GameUi::mount(&mut assets)?;
    let mut clients = Vec::new();
    let mut characters = Vec::new();
    let mut networks = Vec::new();
    let password = std::env::var("DNF_TEST_PASSWORD").context("isolated password missing")?;
    let pvf = dnf_protocol::tls::PvfCheck::new(assets.pvf.raw_bytes());
    for account in ["test", "peer-test"] {
        let (mut client, roster) = Client::connect(&address, account, &password, &pvf)?;
        let character = roster
            .first()
            .context("isolated character missing")?
            .clone();
        let selected = dnf_protocol::town::Selection::parse(&client.select(0)?)?;
        let town =
            dnf_client::town::TownScene::load(&mut assets, selected.town, selected.actor_id)?;
        client.enter_town(&town.entry)?;
        let mut network = PeerNetwork::connect(
            client.peer_config.clone().context("peer config missing")?,
            client.local_ipv4()?,
        )?;
        network.select(Some(selected.actor_id));
        clients.push(client);
        characters.push(character);
        networks.push(network);
    }
    let mut owner = ActiveCharacter::enter(
        assets.equipment()?,
        &assets.pvf,
        &characters[0],
        clients[0]
            .player_data
            .local_details()
            .context("details missing")?,
        0,
    )?;
    let mut replica = ActiveCharacter::enter(
        assets.equipment()?,
        &assets.pvf,
        &characters[0],
        clients[0]
            .player_data
            .local_details()
            .context("details missing")?,
        0,
    )?;
    replica.player.runtime.controlling = false;
    replica.player.skill_environment.controlling = false;
    let origin = Instant::now();
    let mut registration = [None, None];
    while registration.iter().any(Option::is_none) {
        ensure!(
            origin.elapsed() < Duration::from_secs(20),
            "NAT registration timed out"
        );
        for index in 0..2 {
            networks[index].poll(origin.elapsed().as_millis() as u32)?;
            if let Some(body) = networks[index].registration() {
                clients[index].register_peer_address(&body)?;
                registration[index] = Some(body);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let sink = std::net::UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    let mut rows = Vec::new();
    for index in 0..2 {
        let body = registration[index].as_ref().expect("registered NAT");
        rows.push(PeerAddress {
            actor_id: clients[index]
                .player_data
                .actor_id
                .context("actor missing")?,
            inner_ip: std::net::Ipv4Addr::from(<[u8; 4]>::try_from(&body[1..5])?),
            outer_ip: std::net::Ipv4Addr::from(<[u8; 4]>::try_from(&body[5..9])?),
            port: if relay_only {
                sink.local_addr()?.port()
            } else {
                u16::from_be_bytes(body[9..11].try_into()?)
            },
            account: clients[index].peer_config.as_ref().expect("config").account,
            nat: body[0],
            mtu: u32::from_le_bytes(body[11..15].try_into()?),
            stamina: 100,
        });
    }
    let mut members = vec![1, 0, 1, 0, 2];
    for actor in [rows[0].actor_id, rows[1].actor_id, u16::MAX, u16::MAX] {
        members.extend(actor.to_le_bytes());
        members.push(if actor == u16::MAX { 255 } else { 1 });
    }
    members.push(0);
    let addresses = PeerAddress::body(&rows)?;
    for network in &mut networks {
        network.notification(11, &addresses)?;
        network.notification(9, &members)?;
    }
    let idle = args.get(1).is_some_and(|mode| mode == "relay-idle");
    let mut idle_started = None;
    let mut submitted = false;
    let mut received = Vec::new();
    loop {
        ensure!(
            origin.elapsed() < Duration::from_secs(60),
            "peer HP/MP acknowledgement timed out"
        );
        let now = origin.elapsed().as_millis() as u32;
        for (index, network) in networks.iter_mut().enumerate() {
            for (sender, packet) in network.poll(now)? {
                if index == 1 {
                    replica.receive(packet.opcode, &packet.body)?;
                    received.push(json!({"sender":sender,"packet":packet}));
                }
            }
        }
        if !submitted
            && networks
                .iter()
                .all(|network| network.inspect()["peers"][0]["ready"] == true)
        {
            if idle {
                let since = *idle_started.get_or_insert(now);
                if now.wrapping_sub(since) < 32000 {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
            }
            let hp = owner.player.runtime.hp.value - 100;
            let mp = owner.player.usage.mp.value - 40;
            owner.player.runtime.request_hp(hp, true)?;
            owner
                .player
                .usage
                .mp
                .sendSetMpPacket(mp, true, &mut owner.player.skill_environment)?;
            for packet in owner.drain_notifications() {
                networks[0].broadcast(&packet, now)?;
            }
            submitted = true;
        }
        if submitted && received.len() == 2 && networks[0].inspect()["pending"] == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    ensure!(
        replica.player.runtime.hp == owner.player.runtime.hp
            && replica.player.usage.mp.value == owner.player.usage.mp.value,
        "remote state differs"
    );
    let before = replica.status().personal_value(0)?;
    let details = clients[0]
        .player_data
        .local_details()
        .context("details missing")?;
    replica.install_details(&assets.pvf, &characters[0], details, true)?;
    ensure!(
        before == replica.status().personal_value(0)?,
        "details refresh healed current HP"
    );
    let mut ui = GameUi::default();
    ui.bind(clients[0].player_data.clone());
    ui.key("M")?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let mut scene = Scene::from_document(
        "peer/session-probe",
        dnf_pvf::ui::Document {
            encoding: "cp949",
            controls: Vec::new(),
        },
        &mut assets,
    )?;
    ui.build(
        &mut scene,
        &mut assets,
        &mut font,
        &characters[0],
        Some(&replica.status()),
    )?;
    scene.enable_wide_preview();
    let report = scene.render(&mut assets, &mut font, &mut canvas)?;
    println!(
        "{}",
        json!({"owner":owner.status(),"replica":replica.status(),"received":received,"networks":networks.iter().map(PeerNetwork::inspect).collect::<Vec<_>>(),"control_names":scene.document().controls.iter().map(|control|control.name.clone()).collect::<Vec<_>>(),"ui":report,"relay_only":relay_only,"elapsed_ms":origin.elapsed().as_millis()})
    );
    Ok(())
}
