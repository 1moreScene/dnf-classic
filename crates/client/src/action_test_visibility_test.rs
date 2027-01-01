//! 用本机 Script.pvf 和按需重打包的图像验证被动对象最终绘制颜色。
use super::*;
use crate::{map_objects::MapObject, town::MapScene};
use dnf_pvf::{passive_object::PassiveObjectDocument, town::Map};

/// 读取和正式客户端相同的角色及地图资源，使用独立的临时角色。
fn setup() -> Result<(Assets, ActionTest, &'static str)> {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let mut assets = Assets::open(root)?;
    let test = ActionTest::load(&mut assets, 0)?;
    assets.mount("town-area-resources.json")?;
    assets.mount("dungeon-resources.json")?;
    // 与 DungeonScene 一样加载地图物件。8809 和 8104 的贴图来自此包。
    assets.mount("dungeon-maps-resources.json")?;
    let path = "map/lorien/s3.map";
    Ok((assets, test, path))
}

/// 固定使用含两个同编号物件的 MAP，重建画面后比较真实角色、物件颜色及合成结果。
#[test]
fn lorien_object_alpha() -> Result<()> {
    let (mut assets, mut test, path) = setup()?;
    let map = Map::parse(&assets.pvf.read(path)?)?;
    let first = map.animations.len();
    let mut world = MapScene::load(&mut assets, path.into(), map, vec![], None)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let output = std::env::var_os("DNF_MEET_PLAYER_DIR").map(PathBuf::from);
    let mut opaque = vec![];
    for (now, x, expected) in [
        (0, 669, 255),
        (100, 669, 170),
        (200, 669, 85),
        (300, 810, 100),
        (400, 810, 177),
        (500, 810, 255),
    ] {
        let pos = [x, 260, 0];
        for (axis, value) in test.actor.runtime.physics.axes.iter_mut().zip(pos) {
            axis.position = value as f32;
        }
        world.follow_world([x, 260]);
        let mut scene = world.scene_with_object(&mut assets, pos[1], |s, a| {
            test.appearance.draw(s, a, &world, &test.actor, true)
        })?;
        scene.advance(now);
        world.update_object_alpha(&mut scene, &mut assets)?;
        let left = scene.find(&format!("map-animation-{first}"))?;
        let right = scene.find(&format!("map-animation-{}", first + 1))?;
        assert_eq!(scene.state(left)?.animation_alpha, Some(255));
        assert_eq!(
            scene.state(right)?.animation_alpha,
            Some(expected),
            "time {now}"
        );
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(dir) = &output {
            canvas.save(&dir.join(format!("tree-{now}.png")))?;
        }
        if now == 0 {
            opaque = canvas.pixels.clone();
        } else if now == 200 {
            let actual = canvas.pixels.clone();
            scene.set_visible(right, false)?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            check_pixels(&opaque, &canvas.pixels, &actual, 85, "tree");
        }
    }
    Ok(())
}

/// 用相同原图验证 OBJ 缺省、关闭和开启；另测经 ACT 选取主体的真实声明。
#[test]
fn declared_object_alpha() -> Result<()> {
    let (mut assets, mut test, path) = setup()?;
    let mut map = Map::parse(&assets.pvf.read(path)?)?;
    map.passive_objects.clear();
    let first = map.animations.len();
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let (barrel, _) = PassiveObjectDocument::load(&assets.pvf, 5000)?;
    let source = String::from_utf8(assets.pvf.read(&barrel)?)?.replace('\r', "");
    let pos = [669, 260, 0];
    for (axis, value) in test.actor.runtime.physics.axes.iter_mut().zip(pos) {
        axis.position = value as f32;
    }
    for (index, name, tag) in [
        (5000, "missing", None),
        (5000, "off", Some(false)),
        (5000, "barrels", Some(true)),
        (8814, "totem", Some(true)),
    ] {
        let row = [index, 669, 289, 0];
        let object = if tag == Some(true) {
            MapObject::load_area(&mut assets, &[row])?.pop().unwrap()
        } else {
            // 仅替换内存副本中的一项声明，其余 OBJ、编号、当前帧和相机保持相同。
            let replacement = if tag.is_some() {
                "[transparent on meet player]\n0\n"
            } else {
                ""
            };
            let script = source.replace("[transparent on meet player]\n1\n", replacement);
            let doc = PassiveObjectDocument::parse(script.as_bytes())?;
            assert!(doc.diagnostics.is_empty());
            assert_eq!(doc.transparent, tag);
            MapObject::create(&mut assets, 5000, barrel.clone(), doc, row, Default::default())?
        };
        let mut world = MapScene::load(&mut assets, path.into(), map.clone(), vec![object], None)?;
        world.follow_world([pos[0], pos[1]]);
        let mut scene = world.scene_with_object(&mut assets, pos[1], |s, a| {
            test.appearance.draw(s, a, &world, &test.actor, true)
        })?;
        let id = scene.find(&format!("map-animation-{first}"))?;
        world.update_object_alpha(&mut scene, &mut assets)?;
        scene.advance(200);
        world.update_object_alpha(&mut scene, &mut assets)?;
        let enabled = tag == Some(true);
        assert_eq!(
            scene.state(id)?.animation_alpha,
            enabled.then_some(85),
            "{name}"
        );
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(dir) = std::env::var_os("DNF_MEET_PLAYER_DIR") {
            canvas.save(&PathBuf::from(dir).join(format!("{name}.png")))?;
        }
        let actual = canvas.pixels.clone();
        scene.states[id.index()].animation_alpha = Some(255);
        scene.render(&mut assets, &mut font, &mut canvas)?;
        let opaque = canvas.pixels.clone();
        // 8814 的 IMAGE RATE 为 1.2，双线性过滤后边缘有半透明像素。
        // 从已混合的 255 帧反推源色会多舍入一次，直接取当前 ANI 对应的直通 RGBA。
        let player = scene.players[id.index()].as_ref().unwrap();
        let (mut frame, image) =
            player.drawing_frame(scene.mirrored_animations.contains(&id.index()));
        let (path, number) = image.context("物件主体缺少图像")?;
        let sprite = assets.sprite(path, *number)?;
        frame.rgba[3] = 255;
        let raster =
            crate::canvas::HitRaster::prepare(&sprite, frame.position, frame.sprite_style(255, 0))
                .context("物件主体无法生成原色采样")?;
        let [x, y] = scene.state(id)?.position;
        let ([left, top, w, h], pixels) = raster
            .sampled_rgba([x + canvas.ime_origin_x(), y])
            .context("物件主体未使用普通透明混合")?;
        scene.set_visible(id, false)?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        assert!(opaque != canvas.pixels, "missing sprite {name}");
        assert!(
            left >= 0
                && top >= 0
                && left + w <= canvas.width as i32
                && top + h <= canvas.height as i32
        );
        assert_eq!(pixels.len(), (w * h) as usize);
        for (output, opacity) in [(&opaque, 255u32), (&actual, if enabled { 85 } else { 255 })] {
            let mut expected = canvas.pixels.clone();
            for (i, pixel) in pixels.iter().enumerate() {
                let x = left as usize + i % w as usize;
                let y = top as usize + i / w as usize;
                let j = y * canvas.width + x;
                let alpha = (u32::from(pixel[3]) * opacity + 127) / 255;
                let mut rgb = 0;
                for (src, shift) in pixel[..3].iter().zip([16, 8, 0]) {
                    let bg = (canvas.pixels[j] >> shift) & 255;
                    rgb |= ((u32::from(*src) * alpha + bg * (255 - alpha) + 127) / 255) << shift;
                }
                expected[j] = rgb;
            }
            assert_eq!(output.len(), expected.len());
            for (i, (out, sample)) in output.iter().zip(&expected).enumerate() {
                assert_eq!(out, sample, "{name} opacity {opacity} pixel {i}");
            }
        }
    }
    Ok(())
}

/// 分别以不透明画面和隐藏该物件的画面为基准，逐通道检验最终合成。
fn check_pixels(opaque: &[u32], background: &[u32], actual: &[u32], alpha: u32, name: &str) {
    assert!(opaque != background, "missing sprite {name}");
    assert_eq!(opaque.len(), actual.len());
    assert_eq!(background.len(), actual.len());
    for (i, ((a, b), out)) in opaque.iter().zip(background).zip(actual).enumerate() {
        for shift in [0, 8, 16] {
            let expected =
                (((a >> shift) & 255) * alpha + ((b >> shift) & 255) * (255 - alpha) + 127) / 255;
            assert_eq!(
                (out >> shift) & 255,
                expected,
                "{name} pixel {i} shift {shift}"
            );
        }
    }
}

/// 动作生成的实例与地图物件共享计数，附加层不重复计数，实例消亡后及时清理。
#[test]
fn actor_and_map_objects() -> Result<()> {
    use dnf_game::passive_object::ObjectDefinition;
    let (mut assets, mut test, path) = setup()?;
    let map = Map::parse(&assets.pvf.read(path)?)?;
    let tree = map.animations.len() + 1;
    let mut world = MapScene::load(&mut assets, path.into(), map, vec![], None)?;
    let (owner, mut doc) = PassiveObjectDocument::load(&assets.pvf, 5000)?;
    // 仅在测试定义上添加负层附件，确保主体不是排序后的第一项。
    doc.effects.push((doc.basic_motion.clone().unwrap(), -1));
    let obj = ObjectDefinition::from_document(&assets.pvf, 5000, owner, doc)?;
    let id = test
        .actor
        .objects
        .create(obj.into(), [669., 289., 0.], true, 0)?;
    let key = (test.appearance.character.slot, id);
    for (axis, value) in test
        .actor
        .runtime
        .physics
        .axes
        .iter_mut()
        .zip([669., 260., 0.])
    {
        axis.position = value;
    }
    world.follow_world([669, 260]);
    let render = |world: &MapScene, assets: &mut Assets, test: &ActionTest| {
        world.scene_with_layers(
            assets,
            &[260],
            |_| dnf_pvf::town::Layer::Normal,
            |_|test.actor.runtime.network_identity,
            [(&test.appearance, &test.actor)],
            [],
            [],
            |s, a, _| test.appearance.draw_in_map(s, a, world, &test.actor, true),
        )
    };
    for (now, expected) in [(0, 255), (200, 70)] {
        let mut scene = render(&world, &mut assets, &test)?;
        scene.advance(now);
        world.update_object_alpha(&mut scene, &mut assets)?;
        let view = &scene.actor_objects[&key];
        assert_eq!(view.layers.len(), 2);
        assert_eq!(view.primary.index(), view.layers.start + 1);
        for i in view.layers.clone() {
            assert_eq!(scene.states[i].animation_alpha, Some(expected));
        }
        let right = scene.find(&format!("map-animation-{tree}"))?;
        assert_eq!(scene.state(right)?.animation_alpha, Some(expected));
    }
    test.actor.objects.instances[0].destroy()?;
    let mut scene = render(&world, &mut assets, &test)?;
    scene.advance(201);
    world.update_object_alpha(&mut scene, &mut assets)?;
    assert!(scene.actor_objects.is_empty() && world.actor_visibility.is_empty());
    Ok(())
}

/// 验证观察者没有本地角色时，地图物件仍从 OBJ 取得覆盖透明度。
#[test]
fn observer_object_alpha() -> Result<()> {
    use dnf_game::passive_object::visibility::ObjectScene;
    let (mut assets, _, path) = setup()?;
    let mut map = Map::parse(&assets.pvf.read(path)?)?;
    let first = map.animations.len();
    map.passive_objects = vec![[5000, 669, 289, 0]];
    use dnf_protocol::pvp::PvpSeats;
    let mut view = ObjectScene::default();
    // 先读 41 全表，再消费 42 和 43。房间线路模式 0 不应覆盖游戏模式 4。
    let mut list = vec![1, 0, 7, 0, 0, 1, 0, 0, 0, b'A', 0, 0, 2, 0, 0];
    for i in 0..8 {
        list.extend(if i == 6 { [0, 45, 1] } else { [255; 3] });
    }
    list.extend([0; 5]);
    use dnf_protocol::pvp::{PvpRoomInfo, PvpRoomState};
    assert!(PvpRoomInfo::parse_list(&list[..list.len() - 1]).is_err());
    let rooms = PvpRoomInfo::parse_list(&list)?;
    assert!(!view.receive_rooms(302, &rooms));
    assert!(view.receive_rooms(301, &rooms));
    assert_eq!(
        (view.room, view.mode, view.local_seat),
        (Some(7), Some(4), Some(6))
    );
    let state = PvpRoomState::parse(&[7, 0, 1, 6, 2, 0, 0, 0, 0, 0, 0])?;
    assert_eq!(state.room, 7);
    assert_eq!(state.map, 2);
    let packet = |room, team, actor: u16| {
        let [lo, hi] = actor.to_le_bytes();
        PvpSeats::parse(&[room, 0, 0, 1, 6, team, lo, hi])
    };
    assert!(!view.receive_seats(301, &packet(8, 3, 301)?));
    assert!(view.receive_seats(301, &packet(7, 3, 301)?));
    assert!(view.receive_seats(301, &packet(7, 255, u16::MAX)?));
    assert_eq!(view.local_seat, None);
    assert_eq!(view.room, None);
    assert!(!view.receive_seats(301, &packet(7, 4, 301)?));
    assert!(view.receive_rooms(301, &rooms));
    assert!(view.receive_seats(301, &packet(7, 4, 301)?));
    assert!(PvpSeats::parse(&[7, 0, 0, 1, 6, 4, 45]).is_err());
    let mut world = MapScene::load_in_scene(&mut assets, path.into(), map, vec![], None, view)?;
    world.follow_world([669, 260]);
    let mut scene = world.scene_with_object(&mut assets, 260, |_, _| Ok(()))?;
    scene.advance(200);
    world.update_object_alpha(&mut scene, &mut assets)?;
    let id = scene.find(&format!("map-animation-{first}"))?;
    assert_eq!(scene.state(id)?.animation_alpha, Some(100));
    Ok(())
}

/// 真实冰块 ACT 在单人地图激活并进入末动作，移除后不能再阻挡角色。
#[test]
fn trap_lifetime() -> Result<()> {
    use dnf_game::action::{Candidate, Command, Key, Kind};
    let (mut assets, _, path) = setup()?;
    let mut map = Map::parse(&assets.pvf.read(path)?)?;
    // 未启用的活动行在过滤前就占用行号。
    map.passive_objects = vec![[8165, 669, 289, 0], [8809, 669, 289, 0]];
    let mut replica = MapScene::load(&mut assets, path.into(), map.clone(), vec![], None)?;
    let mut world = MapScene::load(&mut assets, path.into(), map, vec![], None)?;
    let actor = Candidate {
        key: Key::Character([1, 1]),
        network: Some([1, 1]),
        kind: Kind::Character(0),
        team: Some(0),
        position: [600, 289, 0],
        right: true,
        level: 1,
        hp: Some(1),
        max: Some(1),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        velocity: None,
        attack: None,
    };
    let candidates: std::sync::Arc<[_]> = std::sync::Arc::from([actor]);
    for now in [100, 10100, 10101] {
        world.advance_traps(&assets.pvf, now, candidates.clone(), false, None)?;
        replica.advance_traps(&assets.pvf, now, candidates.clone(), true, None)?;
        let host = &mut world.traps.as_mut().unwrap().world;
        let peer = &mut replica.traps.as_mut().unwrap().world;
        use dnf_protocol::peer::*;
        for msg in host.take_messages() {
            match msg.opcode {
                DO_BEHAVIOR => {
                    peer.receive_behavior(&BehaviorPacket::decode_body(&msg.body)?, now)?
                }
                SET_STATE => {
                    peer.receive_object_state(&SetStatePacket::decode_body(&msg.body)?, now)?
                }
                DESTROY_OBJECT => {
                    peer.receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?
                }
                _ => panic!("unknown MAP packet {}", msg.opcode),
            }
        }
        assert_eq!(peer.instances[0].local_identity(), [MAP_OBJECT_NETWORK, 1]);
        assert!(peer.take_messages().is_empty());
        assert_eq!(
            world.collision_map().passive_objects.len(),
            usize::from(now <= 10100)
        );
    }
    let peer = &mut replica.traps.as_mut().unwrap().world;
    assert!(matches!(peer.directed.as_slice(), [(_,_,Command::SpawnSummon(s))] if s.index==50078));
    let traps = world.traps.as_ref().unwrap();
    assert!(
        matches!(traps.world.directed.as_slice(), [(_,_,Command::SpawnSummon(s))] if s.index == 50078)
    );
    assert!(
        traps.world.instances[0]
            .animation_path()
            .ends_with("/icehalf.ani")
    );
    Ok(())
}

/// 8104 的 21h 原行触发 48012 预警。接收方须先回放声明，再在房主席位接收创建。
#[test]
fn map_warning_peer() -> Result<()> {
    use dnf_game::{action::{Candidate,Key,Kind},passive_object::ObjectWorld,particle_scene::ParticleScene};
    use dnf_protocol::peer::*;
    let (mut assets,_,path)=setup()?;
    let mut map=Map::parse(&assets.pvf.read(path)?)?;
    map.passive_objects=vec![[8104,1019,440,0]];
    let mut host=MapScene::load(&mut assets,path.into(),map.clone(),vec![],None)?;
    let mut peer=MapScene::load(&mut assets,path.into(),map,vec![],None)?;
    let id=[0x111,11];
    let scene:std::sync::Arc<[_]>=std::sync::Arc::from([Candidate {
        key:Key::Character(id), network:Some(id),kind:Kind::Character(2),team:Some(0),
        position:[1019,440,0],right:true,level:1,hp:Some(1),max:Some(1),mp:None,
        alive:true,confused:false,master:None,ai_target:None,velocity:None,attack:None,
    }]);
    let mut actor=ObjectWorld::default();
    let mut replica=ObjectWorld::default();
    let mut particles=ParticleScene::default();
    let mut count=0;
    actor.install_scene(id,false,scene.clone());
    replica.install_scene(id,true,scene.clone());
    for now in [0,4999,5000,5001,7601] {
        host.advance_traps(&assets.pvf,now,scene.clone(),false,Some((2,&mut actor)))?;
        peer.advance_traps(&assets.pvf,now,scene.clone(),true,Some((2,&mut replica)))?;
        let receiver=&mut peer.traps.as_mut().unwrap().world;
        for msg in host.traps.as_mut().unwrap().world.take_messages() {
            match msg.opcode {
                DO_BEHAVIOR => receiver.receive_behavior(&BehaviorPacket::decode_body(&msg.body)?,now)?,
                SET_STATE => receiver.receive_object_state(&SetStatePacket::decode_body(&msg.body)?,now)?,
                _ => panic!("unexpected MAP opcode {}",msg.opcode),
            }
            receiver.route_map_children(2,&mut replica);
        }
        particles.advance(&assets.pvf,&mut actor,now)?;
        for msg in actor.take_messages() {
            assert_eq!(msg.opcode,CREATE_PASSIVE_OBJECT);
            let p=StationaryObjectPacket::<24>::decode_body(&msg.body)?;
            assert_eq!(p.identity[0],passive_network(2));
            assert_eq!(p.index,48012);
            assert_eq!(WarningData::header(&p.data)?.index,8105);
            assert!(replica.receive_act_warning(&assets.pvf,&p,now)?);
            assert!(!replica.receive_act_warning(&assets.pvf,&p,now)?);
            count+=1;
        }
    }
    assert_eq!(count,1);
    Ok(())
}
