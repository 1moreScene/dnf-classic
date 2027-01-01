//! 山脊与利库天井使用原 MAP 行、攻击框和 21h 编号。
use super::*;
use dnf_protocol::peer::{HIT, HP_DAMAGE, HitPacket, MAP_OBJECT_NETWORK};

#[path = "ridge_snowball_test.rs"]
mod snowball;

#[path = "ridge_snowball_solo_test.rs"]
mod snowball_solo;

/// 逐图核对管理者、地刺、投石车和栅栏，落雪与普通飘雪粒子不可混用。
#[test]
fn ridge_rooms() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, active) = room_fixture_test::setup_monsters(&mut assets, 0, 1, (6, 40))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut totals = [0; 5];
    for map in (5601..=5611).chain(9000..=9011).chain([60028, 60030]) {
        load_object_room(&mut scene, &active, &mut assets, &maps, map)?;
        scene
            .world
            .advance_traps(&assets.pvf, 0, [].into(), false, None)?;
        for (row, &[id, x, y, z]) in maps.maps[&map].map.passive_objects.iter().enumerate() {
            let Some(i) = [48046, 48047, 8107, 8104, 8128]
                .iter()
                .position(|&n| n == id)
            else {
                continue;
            };
            totals[i] += 1;
            let o = scene
                .world
                .traps
                .as_ref()
                .unwrap()
                .world
                .instances
                .iter()
                .find(|o| o.local_identity() == [MAP_OBJECT_NETWORK, row as u16])
                .with_context(|| format!("MAP {map} 缺少第 {row} 行 OBJ {id}"))?;
            assert_eq!(o.definition.index, id as u32);
            assert_eq!(o.position(), [x, y, z]);
            if id == 8107 {
                assert!(o.target_controlled_field() && o.device_attack());
                assert!(o.field_timer().is_none());
                assert_eq!(o.attack_boxes(), vec![[-17, -10, -13, 33, 23, 103]]);
                assert_eq!(o.attack.as_ref().unwrap().damage, 300.);
            }
        }
    }
    assert_eq!(&totals[..4], &[1, 11, 11, 6]);
    assert!(totals[4] > 0);
    Ok(())
}

/// 受击席依据普通命中记录只提交一次 13 和 14，房主按原行号回放，不使用决斗场地刺计时器。
#[test]
fn ridge_needle_party() -> Result<()> {
    use crate::dungeon::equipment::tests::{party_room, transfer};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut source, actor) = room_fixture_test::setup_monsters(&mut assets, 0, 1, (6, 42))?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (mut host, mut local) = party_room(&mut assets, 9, 0)?;
    let (mut guest, mut player) = party_room(&mut assets, 10, 0)?;
    let start = local.player.runtime.resources.now_ms;
    for (scene, remote) in [(&mut host, false), (&mut guest, true)] {
        load_object_room(&mut source, &actor, &mut assets, &maps, 9007)?;
        std::mem::swap(&mut scene.world, &mut source.world);
        scene
            .world
            .advance_traps(&assets.pvf, start, [].into(), remote, None)?;
        scene.outgoing.clear();
    }
    let o = host
        .world
        .traps
        .as_ref()
        .unwrap()
        .world
        .instances
        .iter()
        .find(|o| o.definition.index == 8107)
        .unwrap();
    let key = o.local_identity();
    for r in [
        &mut host.others[0].active.player.runtime,
        &mut player.player.runtime,
    ] {
        r.damage.clock = || 0;
        r.attributes.set_base("[stuck resistance]", -100000)?;
        for (axis, value) in r.physics.axes.iter_mut().zip(o.position()) {
            axis.position = value as f32;
        }
        assert!(o.character_contact(r).is_some());
    }
    let initial = player.player.runtime.hp.value;
    host.attack_members(&mut local, &assets.pvf)?;
    assert!(!host.outgoing.iter().any(|p| p.opcode == HIT));
    guest.attack_members(&mut player, &assets.pvf)?;
    let after = player.player.runtime.hp.value;
    assert!(after < initial);
    guest.attack_members(&mut player, &assets.pvf)?;
    assert_eq!(player.player.runtime.hp.value, after);
    let mut seen = Vec::new();
    for msg in transfer(1, std::mem::take(&mut guest.outgoing))? {
        if msg.opcode == HIT {
            let p = HitPacket::decode_body(&msg.body)?;
            assert_eq!(p.attacker, key);
            assert_eq!(Some(p.target), player.player.runtime.network_identity);
            assert!(!p.stuck);
        }
        seen.push(msg.opcode);
        assert!(host.receive(10, msg, &mut local, &assets.pvf)?);
    }
    assert_eq!(seen, [HIT, HP_DAMAGE]);
    assert_eq!(host.others[0].active.player.runtime.hp.value, after);
    Ok(())
}

/// 861310 先绘制本体，再以原帧和两种朝向绘制最近五个坐标。移除残影要能看出像素差。
#[test]
fn ridge_monster_pixels() -> Result<()> {
    use dnf_protocol::{
        dungeon::MapCreateInfo,
        party::Party,
        peer::{MotionPacket, ObjectMessage, SetStatePacket},
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut font = Font::new(assets.font()?)?;
    let host = active.actor_id.wrapping_add(1);
    let party = Party {
        id: 1,
        title: 0,
        capacity: 4,
        leader: 0,
        members: [Some(host), Some(active.actor_id), None, None],
    };
    let mut full = Canvas::desktop()?;
    let mut base = Canvas::desktop()?;
    for (id, row) in [(5604, 0), (5609, 0), (5609, 1), (5610, 1), (5611, 1)] {
        let index = maps.maps[&id].map.dungeon.placement(row).unwrap().index;
        scene.entry.loading_room()?.start.info = MapInfo::Create(MapCreateInfo {
            map_index: id,
            items: vec![],
            hell_enabled: 0,
            monsters: vec![MapMonster {
                prefix: 0,
                list_index: row,
                monster_unique_id: 10000,
                monster_index: index.try_into()?,
                monster_level: 42,
                monster_type: 0,
                is_box_monster: 0,
                box_index: 0,
            }],
        });
        load_object_room(&mut scene, &active, &mut assets, &maps, id)?;
        scene.combat =
            combat::RoomCombat::load(&mut assets, &maps, scene.entry.loading_room()?, false, 0)?;
        let b = &mut scene.combat.battle;
        b.install_control(active.actor_id, Some(party), 0);
        let [owner, uid] = b.monsters[0].identity();
        let state = |code, arguments| {
            ObjectMessage::State(SetStatePacket {
                network_id: owner,
                object_id: uid,
                state: code,
                arguments,
            })
        };
        let [x, y, z] = b.monsters[0].position();
        assert!(b.receive_object(host, state(0, vec![]), &scene.world.collision_map)?);
        if matches!(id, 5610 | 5611) {
            // 8624C1 与 8625B4 独立于动作起点。进入咆哮前先等待一秒。
            b.update(&mut active.player, &scene.world.collision_map, 1000, &[])?;
            let args = if id == 5611 { vec![0] } else { vec![] };
            assert!(b.receive_object(host, state(21, args), &scene.world.collision_map)?);
            assert!(
                b.monsters[0]
                    .ridge_overlay(|| panic!("首秒没有叠画"))
                    .is_none()
            );
            b.update(&mut active.player, &scene.world.collision_map, 1001, &[])?;
            let mut roll = [7, 0].into_iter();
            assert_eq!(
                b.monsters[0].ridge_overlay(|| roll.next().unwrap()),
                Some(([-4, 3], [255, 0, 0, 200]))
            );
            scene.world.follow_world([x, y]);
            for face in [false, true] {
                let m = &mut scene.combat.battle.monsters[0];
                m.right = face;
                let layers = m.layers().len();
                let mut view = scene.scene(&mut assets, &mut font, &active)?;
                view.render(&mut assets, &mut font, &mut full)?;
                for layer in 0..layers {
                    let c = view.find(&format!("mob-tint-{uid}-{layer}"))?;
                    assert_eq!(
                        view.states[c.index()].animation_color,
                        Some([255, 0, 0, 200])
                    );
                    assert_eq!(view.mirrored_animations.contains(&c.index()), !face);
                    view.set_alpha(c, 0)?;
                }
                view.render(&mut assets, &mut font, &mut base)?;
                assert!(full.pixels != base.pixels, "{index} face={face}");
            }
            let b = &mut scene.combat.battle;
            assert!(b.receive_object(host, state(0, vec![]), &scene.world.collision_map)?);
            assert!(b.monsters[0].ridge_overlay(|| 0).is_none());
            assert!(b.receive_object(host, state(8, vec![3]), &scene.world.collision_map)?);
            assert_eq!(b.monsters[0].ridge_overlay(|| 0).is_some(), id == 5611);
            continue;
        }
        let mut samples = vec![];
        for i in 0..6 {
            let pos = [x + i * 22, y, z];
            assert!(b.receive_object(
                host,
                ObjectMessage::Motion(MotionPacket {
                    object: [owner, uid],
                    owner: [0x111, host],
                    room: [0; 2],
                    position: pos.map(|v| v as f32),
                    velocity: [0.; 3],
                    acceleration: [0; 3],
                    remaining: [0; 3],
                    direction: 1
                }),
                &scene.world.collision_map
            )?);
            b.update(&mut active.player, &scene.world.collision_map, i * 100, &[])?;
            samples.insert(0, b.monsters[0].position());
            assert!(b.monsters[0].elite_traces().is_empty());
        }
        assert!(b.receive_object(host, state(8, vec![3]), &scene.world.collision_map)?);
        b.update(&mut active.player, &scene.world.collision_map, 501, &[])?;
        let traces = b.monsters[0].elite_traces();
        assert_eq!(
            traces.iter().map(|(_, a)| *a).collect::<Vec<_>>(),
            [150, 120, 90, 60, 30],
            "{index}"
        );
        assert_eq!(
            traces.iter().map(|(p, _)| *p).collect::<Vec<_>>(),
            samples[..5]
        );
        scene.world.follow_world([samples[2][0], y]);
        for face in [false, true] {
            let m = &mut scene.combat.battle.monsters[0];
            m.right = face;
            let layers = m.layers().len();
            let mut view = scene.scene(&mut assets, &mut font, &active)?;
            view.render(&mut assets, &mut font, &mut full)?;
            for (i, (_, alpha)) in traces.iter().enumerate() {
                for layer in 0..layers {
                    let c = view.find(&format!("mob-trace-{uid}-{i}-{layer}"))?;
                    assert_eq!(view.states[c.index()].alpha, *alpha);
                    assert_eq!(view.mirrored_animations.contains(&c.index()), !face);
                    view.set_alpha(c, 0)?;
                }
            }
            view.render(&mut assets, &mut font, &mut base)?;
            assert!(full.pixels != base.pixels, "{index} face={face}");
        }
        let b = &mut scene.combat.battle;
        assert!(b.receive_object(host, state(0, vec![]), &scene.world.collision_map)?);
        assert!(b.monsters[0].elite_traces().is_empty());
    }
    Ok(())
}
