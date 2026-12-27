//! 用同一角色的控制席、接收席回放杰克爆弹的施法、15h、09h、接触和回收。
use crate::{
    character::{StateRequest, movement::MovementDirection, state::CharacterState},
    collision::CollisionBox,
    jobs::player::PlayerCharacter,
    passive_object::{ObjectWorld, PassiveObject},
};
use anyhow::{Context, Result};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{
        CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, SET_PARTICLE,
        SetParticlePacket, StationaryObjectPacket, passive_network,
    },
};
use dnf_pvf::Archive;
use serde_json::Value;

const OWNER: [u16; 2] = [0x111, 7];
const SEAT: u8 = 1;
const HEIGHT: i32 = 80;

/// 读取当前客户端 PVF 和原映像隔离执行保存的两种施法向量及创建参数。
fn resources() -> Result<(Archive, Value)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(
        root.join("dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let evidence = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/noirpera-mage-native.json"),
    )?)?;
    Ok((pvf, evidence))
}

/// 两席均按角色技能表加载原 OBJ，空中测试可单独移除被动验证接收条件。
fn mage(a: &Archive, level: u8, air: bool, right: bool, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(
        a,
        3,
        [400., 230., if air { HEIGHT as f32 } else { 0. }],
        4,
        0,
        60,
        1,
    )?;
    let mut skills = vec![[15, level]];
    if air {
        skills.push([42, 1]);
    }
    p.install_skills(a, &skills)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.objects.install_scene(OWNER, remote, [].into());
    Ok(p)
}

/// 通过 743170 的准备和出手向量生成对象。接收席播放同一动作，只等待控制席创建。
fn cast(p: &mut PlayerCharacter, evidence: &Value, air: bool, fraction: i32) -> Result<()> {
    let sample = evidence["casting_arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| {
            row["skill"] == 15 && row["prepare"] == 0 && row["state"] == if air { 6 } else { 0 }
        })
        .context("缺少原杰克爆弹施法向量")?;
    let args: Vec<i32> = serde_json::from_value(sample["output"]["arguments"].clone())?;
    let elapsed = args[11] * fraction / 1000;
    for arguments in [args, vec![1, elapsed]] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(())
}

/// 保留实际创建、运动通知、销毁的发送顺序，接收席也检查是否意外回发。
fn packets(p: &mut PlayerCharacter) -> Result<Vec<PeerMessage>> {
    let mut out = Vec::new();
    p.objects.publish_creations(SEAT, &mut out)?;
    out.extend(p.objects.take_messages());
    p.objects.publish_removals(&mut out)?;
    Ok(out)
}

/// 74EBA9 的实际创建参数和附加字节。错误数据在合法包之前送达，不能预占身份。
fn receive_launch<const N: usize>(
    peer: &mut PlayerCharacter,
    msg: &PeerMessage,
    sample: &Value,
    right: bool,
) -> Result<[u16; 2]> {
    let p = StationaryObjectPacket::<N>::decode_body(&msg.body)?;
    let out = &sample["output"];
    let args: Vec<i32> = serde_json::from_value(out["arguments"].clone())?;
    assert_eq!(msg.opcode, CREATE_PASSIVE_OBJECT);
    assert_eq!(p.owner, Some(OWNER));
    assert_eq!(p.identity[0], passive_network(SEAT));
    assert_eq!((i32::from(p.index), p.parameter), (args[0], args[1]));
    assert_eq!(p.direction, right.into());
    let z = if sample["air"] == true { HEIGHT } else { 0 };
    assert_eq!(
        p.position.map(i32::from),
        [
            400 + if right { args[4] } else { -args[4] },
            230 + args[5],
            z + args[6],
        ]
    );
    let bytes = p
        .data
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    assert_eq!(bytes, out["data"].as_str().unwrap());
    assert!(!peer.receive_mage_stationary_body(&msg.body, 0, 0)?);
    assert!(!peer.receive_mage_stationary_body(&msg.body[..msg.body.len() - 1], SEAT, 0)?);
    if N == 10 {
        let mut charged = p.clone();
        charged.data[..2].copy_from_slice(&500u16.to_le_bytes());
        assert!(!peer.receive_mage_stationary_body(&charged.message().body, SEAT, 0)?);
    }
    for i in 0..4 {
        let mut bad = p.clone();
        match i {
            0 => bad.owner = Some([OWNER[0], OWNER[1] + 1]),
            1 => bad.parameter = 0,
            2 => bad.data[..2].copy_from_slice(&1001u16.to_le_bytes()),
            _ => bad.data[N - 1] ^= 1,
        }
        assert!(!peer.receive_mage_stationary_body(&bad.message().body, SEAT, 0)?);
    }
    assert!(peer.objects.instances.is_empty());
    assert!(peer.receive_mage_stationary_body(&msg.body, SEAT, 0)?);
    assert!(!peer.receive_mage_stationary_body(&msg.body, SEAT, 0)?);
    Ok(p.identity)
}

/// 69B828 依次写寿命、俯仰及两份速度，检查 09h 完整运动块与只安装一次的条件。
fn receive_flight(
    peer: &mut PlayerCharacter,
    msg: &PeerMessage,
    id: [u16; 2],
    now: i32,
    life: i32,
    air: bool,
) -> Result<()> {
    let p = SetParticlePacket::decode_body(&msg.body)?;
    assert_eq!(p.identity, id);
    let (raw, age) = p.motion.context("杰克爆弹缺少运动块")?;
    assert_eq!(age, 0);
    let field = |i: usize| i32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
    assert_eq!((field(18), field(22)), (320, 320));
    assert_eq!(field(80), if air { -35 } else { 0 });
    assert_eq!(field(89), life);
    // 空中允许在 -35° 的基础上辅助瞄准，俯仰和水平角都移出原 15° 区间。
    for i in [18, 22, 76, 80, 89] {
        let mut bad = p.clone();
        bad.motion.as_mut().unwrap().0[i] ^= 16;
        assert!(!peer.objects.receive_particle_change(&bad, now)?);
    }
    let mut bad = p.clone();
    bad.motion.as_mut().unwrap().1 = 1;
    assert!(!peer.objects.receive_particle_change(&bad, now)?);
    assert!(peer.objects.receive_particle_change(&p, now)?);
    assert!(!peer.objects.receive_particle_change(&p, now)?);
    Ok(())
}

/// 取真实移动 ANI 的攻击框，与目标框交叠后取偏离弹心的交集，区分命中与落地爆点。
fn contact(o: &PassiveObject) -> Result<CollisionBox> {
    let bounds = *o.attack_box_slice().first().context("移动阶段没有攻击框")?;
    let attack = CollisionBox::from_bounds(bounds).in_world(o.position(), o.motion.right);
    let mut target = attack;
    target.origin[0] += target.size[0] * 0.5;
    attack.intersection(target).context("攻击框与目标未相交")
}

/// 检查起手及飞行两套主体与火焰层。69B1D0 同时写入旋转，附层跟随同一倍率。
fn check_layers(o: &PassiveObject, layer: i32, scale: f32, air: bool) -> Result<()> {
    let body = o.animation.as_ref().context("缺少爆弹主体")?;
    let fire = o
        .attached
        .iter()
        .find(|a| a.layer == layer)
        .context("缺少爆弹火焰")?;
    assert!((o.body_scale() - scale).abs() < 0.000001);
    assert_eq!(o.layer_scale(layer), o.body_scale());
    assert_eq!(body.rotation, fire.clock.rotation);
    assert_eq!(body.rotation < 0., air);
    Ok(())
}

/// 69AE40 使用原创建者与技能参数。越界位置、错误伤害或身份重放不能占用另一颗父弹。
fn receive_explosion(
    peer: &mut PlayerCharacter,
    msg: &PeerMessage,
    now: i32,
    expected: (i32, u16, i16),
) -> Result<StationaryObjectPacket<4>> {
    let p = StationaryObjectPacket::<4>::decode_body(&msg.body)?;
    let (fixed, scale, bonus) = expected;
    assert_eq!((p.owner, p.index, p.parameter), (Some(OWNER), 23016, fixed));
    assert_eq!(p.identity[0], passive_network(SEAT));
    assert_eq!(p.data[..2], scale.to_le_bytes());
    assert_eq!(p.data[2..], bonus.to_le_bytes());
    for i in 0..3 {
        let mut bad = p.clone();
        match i {
            0 => bad.position[0] = i16::MAX,
            1 => bad.data[2] ^= 1,
            _ => bad.parameter += 1,
        }
        assert!(!peer.receive_mage_stationary_body(&bad.message().body, SEAT, now)?);
    }
    assert!(peer.receive_mage_stationary_body(&msg.body, SEAT, now)?);
    assert!(!peer.receive_mage_stationary_body(&msg.body, SEAT, now)?);
    let mut replay = p.clone();
    replay.identity[1] += 1;
    assert!(!peer.receive_mage_stationary_body(&replay.message().body, SEAT, now)?);
    Ok(p)
}

/// 原 69B240 的等级、蓄力样本取自 tests/reference_mage_objects_exe.py 的 jol_parameters。
/// 覆盖负加成、半蓄截断、满蓄倍率、空中俯角及两种爆炸入口，未执行外部网络传输。
#[test]
fn mage_jol_player_peer() -> Result<()> {
    let (pvf, evidence) = resources()?;
    for (rank, fraction, air, right, hit, life, scale, explosion) in [
        (1, 0, true, false, true, 700, 1.0, (20, 60, -10)),
        (1, 0, true, true, false, 700, 1.0, (20, 60, -10)),
        (1, 500, false, true, true, 875, 1.1, (19, 63, 57)),
        (1, 1000, false, false, false, 1050, 1.2, (20, 66, 125)),
        (20, 1000, false, true, true, 1575, 1.8, (32, 82, 350)),
    ] {
        let sample = evidence["jol_producer"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["level"] == rank && v["fraction"] == fraction && v["air"] == air)
            .context("缺少原杰克爆弹发射样本")?;
        let mut host = mage(&pvf, rank, air, right, false)?;
        let mut peer = mage(&pvf, rank, air, right, true)?;
        for p in [&mut host, &mut peer] {
            cast(p, &evidence, air, fraction)?;
        }
        assert!(packets(&mut peer)?.is_empty());
        let created = packets(&mut host)?;
        assert_eq!(created.len(), 1);
        let msg = &created[0];
        let id = if air {
            let mut unlearned = mage(&pvf, rank, false, right, true)?;
            assert!(!unlearned.receive_mage_stationary_body(&msg.body, SEAT, 0)?);
            assert!(unlearned.objects.instances.is_empty());
            receive_launch::<10>(&mut peer, msg, sample, right)?
        } else {
            receive_launch::<6>(&mut peer, msg, sample, right)?
        };
        for p in [&host, &peer] {
            let o = &p.objects.instances[0];
            assert_eq!(o.peer_id, Some(id));
            assert!(o.particle.is_none());
            check_layers(o, -2, scale, air)?;
        }
        let mut launched = None;
        let mut center = None;
        let mut exploded = false;
        let mut removed = false;
        for now in (10..=3000).step_by(10) {
            host.update(now, &Default::default(), None)?;
            peer.update(now, &Default::default(), None)?;
            if let Some(request) = host.runtime.pending_request().cloned() {
                peer.receive_state(&request)?;
            }
            host.apply_local_notifications()?;
            if let Some(at) = launched
                && now == at + 50
            {
                let o = &host.objects.instances[0];
                let copy = &peer.objects.instances[0];
                assert_eq!(o.position(), copy.position());
                assert_eq!(o.attack_boxes(), copy.attack_boxes());
                assert!(
                    o.animation_path()
                        .to_ascii_lowercase()
                        .ends_with("launchjolmove.ani")
                );
                check_layers(o, -1, scale, air)?;
                check_layers(copy, -1, scale, air)?;
                let bounds = contact(o)?;
                host.objects.instances[0].jol_hit(true, bounds);
                assert!(!host.objects.instances[0].contact_created);
            }
            if hit
                && let Some(at) = launched
                && now == at + 60
            {
                let bounds = contact(&host.objects.instances[0])?;
                center = Some(bounds.center());
                for _ in 0..2 {
                    host.objects
                        .contact_creation(0, &bounds, Some(OWNER[1]), true, now)?;
                }
            }
            for m in packets(&mut host)? {
                match m.opcode {
                    SET_PARTICLE => {
                        assert!(launched.replace(now).is_none());
                        receive_flight(&mut peer, &m, id, now, life, air)?;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        assert!(!exploded);
                        assert!(hit || air, "平射纯寿命结束不走运动碰撞回调");
                        assert_eq!(center.is_some(), hit);
                        if !hit {
                            assert!(now - launched.unwrap() < life, "空中爆弹应在寿命内落地");
                        }
                        let p = receive_explosion(&mut peer, &m, now, explosion)?;
                        if let Some(point) = center {
                            assert_eq!(p.position.map(i32::from), point);
                        }
                        for actor in [&host, &peer] {
                            let o = actor
                                .objects
                                .instances
                                .iter()
                                .find(|o| o.peer_id == Some(p.identity))
                                .context("已发爆炸未安装")?;
                            assert_eq!(o.position(), p.position.map(i32::from));
                            let attack =
                                o.attack.as_ref().context("爆炸未安装 FireExplosion.atk")?;
                            assert!(attack.weapon_damage_apply);
                            assert_eq!(attack.damage, explosion.0 as f32);
                            assert_eq!(attack.damage_bonus, i32::from(explosion.2));
                            assert_eq!(o.body_scale(), f32::from(explosion.1) * 0.01);
                        }
                        exploded = true;
                    }
                    DESTROY_OBJECT => {
                        let uid = DestroyObjectPacket::decode_body(&m.body)?.0;
                        if uid == id {
                            assert_eq!(exploded, hit || air);
                            if !exploded {
                                assert!(now - launched.unwrap() >= life);
                            }
                            removed = true;
                        }
                        peer.objects.receive_destroy(uid)?;
                    }
                    _ => {}
                }
            }
            assert!(packets(&mut peer)?.is_empty());
        }
        assert!(launched.is_some() && removed);
        assert_eq!(exploded, hit || air);
    }
    Ok(())
}

/// 从 13h 成功命中后的交集回调开始，验证受击方分配编号、原法师保留归属。
#[test]
fn mage_jol_target_controller() -> Result<()> {
    let (pvf, evidence) = resources()?;
    let mut shooter = mage(&pvf, 1, false, true, false)?;
    let mut mirror = mage(&pvf, 1, false, true, true)?;
    for actor in [&mut shooter, &mut mirror] {
        cast(actor, &evidence, false, 500)?;
    }
    let launch = packets(&mut shooter)?;
    assert_eq!(launch.len(), 1);
    assert!(mirror.receive_mage_stationary_body(&launch[0].body, SEAT, 0)?);
    let target = 11;
    let network = passive_network(0);
    let mut allocator = ObjectWorld::default();
    let mut sent = Vec::new();
    for now in (10..=1000).step_by(10) {
        shooter.update(now, &Default::default(), None)?;
        mirror.update(now, &Default::default(), None)?;
        for m in packets(&mut shooter)? {
            assert_eq!(m.opcode, SET_PARTICLE);
            let p = SetParticlePacket::decode_body(&m.body)?;
            assert!(mirror.objects.receive_particle_change(&p, now)?);
        }
        let projectile = &mirror.objects.instances[0];
        if projectile.particle.is_none() || projectile.attack_box_slice().is_empty() {
            continue;
        }
        let bounds = contact(projectile)?;
        let local_id = projectile.id;
        for _ in 0..2 {
            mirror
                .objects
                .mage_projectile_contact(local_id, bounds, target, true, now)?;
        }
        mirror
            .objects
            .send_contact_children(target, network, &mut allocator, now, &mut sent)?;
        assert_eq!(sent.len(), 1);
        let p = StationaryObjectPacket::<4>::decode_body(&sent[0].body)?;
        assert_eq!((p.owner, p.identity[0]), (Some(OWNER), network));
        assert_eq!((p.index, p.parameter, p.data), (23016, 19, [63, 0, 57, 0]));
        assert_eq!(p.position.map(i32::from), bounds.center());
        assert!(!shooter.objects.receive_contact_child(target, &p, now)?);
        let source = shooter.objects.instances[0].id;
        shooter
            .objects
            .mage_projectile_contact(source, bounds, target, false, now)?;
        assert!(!shooter.objects.receive_contact_child(OWNER[1], &p, now)?);
        let mut bad = p.clone();
        bad.position[1] += 1;
        assert!(!shooter.objects.receive_contact_child(target, &bad, now)?);
        assert!(shooter.objects.receive_contact_child(target, &p, now)?);
        assert!(!shooter.objects.receive_contact_child(target, &p, now)?);
        for actor in [&mut shooter, &mut mirror] {
            assert_eq!(actor.objects.instances.len(), 2);
            assert_eq!(actor.objects.instances[1].peer_id, Some(p.identity));
            assert!(packets(actor)?.is_empty());
        }
        return Ok(());
    }
    anyhow::bail!("杰克爆弹未进入可命中的移动阶段")
}
