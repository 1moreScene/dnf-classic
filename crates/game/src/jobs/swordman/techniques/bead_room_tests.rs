//! 洛兰真实地图、门区覆盖和鬼印珠的创建、碰撞及双端注销。
use super::*;
use crate::{dungeon::Direction as Gate, world::CNRDMap};
use dnf_pvf::{
    appearance::numbered_paths,
    passive_object::{PassiveObjectDocument, relative},
    town::{Map, Tile, dungeon::DungeonScript},
};

/// 取洛兰 3 的左右门坐标和 DGN 登记的两个普通出口，沿用客户端的通行表合并函数。
fn lorien(a: &Archive) -> Result<(CNRDMap, CNRDMap)> {
    let path = "map/lorien/s2.map";
    let scene = Map::parse(&a.read(path)?)?;
    let base = CNRDMap::load(a, path, &scene)?;
    let mut room = base.clone();
    let [left, right, ..] = scene.dungeon.pathgate_pos.unwrap();
    let [ln, _, _, rn, ..] = DungeonScript::parse(&a.read("dungeon/act1/lorien.dgn")?)?
        .pathgate_object
        .unwrap();
    let paths = numbered_paths(&a.read("passiveobject/passiveobject.lst")?)?;
    for (dir, pos, id) in [(Gate::Left, left, ln), (Gate::Right, right, rn)] {
        let (path, doc) = PassiveObjectDocument::load_indexed(a, id.try_into()?, &paths)?;
        for (name, &offset) in doc.string_data.iter().zip(doc.int_data.as_chunks::<2>().0) {
            let file = relative(&path, name)?;
            if file.ends_with(".til") {
                room.apply_pathgate(dir, pos, offset, &Tile::parse(&a.read(&file)?)?)?;
            }
        }
    }
    assert_eq!(room.columns(), 70);
    for x in [0, 5, 64, 69] {
        assert_eq!(base.pass_type(x, 17), 0);
        assert_eq!(room.pass_type(x, 17), 2);
    }
    Ok((base, room))
}

/// 由快捷键施放 2。碰撞时镜像保留现场，等控制端 17h 送达后只播一次相同位置的收尾。
fn shoot(a: &Archive, map: &CNRDMap, right: bool, distance: i32, gate: bool) -> Result<()> {
    let mut p = actor(a)?;
    let mut peer = actor(a)?;
    peer.runtime.controlling = false;
    peer.objects.remote = true;
    let width = map.columns() as i32 * 16;
    let x = if right { width - distance } else { distance };
    for player in [&mut p, &mut peer] {
        player.runtime.resources.facing = if right {
            Direction::Right
        } else {
            Direction::Left
        };
        player.runtime.physics.axes[0].position = x as f32;
        player.runtime.physics.axes[1].position = 210.;
        asura::grant_mark(
            &mut player.runtime,
            &mut player.skill_environment.modifier,
            0,
        )?;
    }
    let mut device = Default::default();
    let mut birth = None;
    for now in (10..=1200).step_by(10) {
        peer.update(now, &Default::default(), Some(map))?;
        for msg in step_on_map(
            &mut p,
            &mut device,
            now,
            (now == 10).then_some(2),
            Some(map),
        )? {
            match msg.opcode {
                SET_STATE => {
                    let packet = SetStatePacket::decode_body(&msg.body)?;
                    enter(&mut peer, p.runtime.action.state, &packet.arguments)?;
                }
                CREATE_PASSIVE_OBJECT => {
                    assert!(peer.receive_mastery_object(&msg.body, 1, now)?);
                    let o = p.objects.instances.last().unwrap();
                    assert_eq!(o.definition.index, 20032);
                    assert_eq!(o.position(), [x + if right { 150 } else { -150 }, 210, 68]);
                    assert!(birth.replace(now).is_none());
                }
                DESTROY_OBJECT => {
                    let elapsed = now - birth.context("missing bead creation")?;
                    if distance < 150 {
                        assert_eq!(elapsed, 10);
                    } else {
                        assert!(elapsed > 10);
                    }
                    let mirror = peer
                        .objects
                        .instances
                        .iter()
                        .find(|o| !o.dead)
                        .context("expected live mirror until 17h")?;
                    let id = mirror.local_identity();
                    let point = mirror.position();
                    assert_eq!(msg.body, id.map(u16::to_le_bytes).concat());
                    assert_eq!(
                        map.contains_x(point[0]),
                        gate,
                        "{right} {distance} {point:?}"
                    );
                    if gate {
                        // 1×1 足迹包含右端点，右向可在前一格的最后一像素撞门。
                        let col = (point[0] + i32::from(right)) as usize / 16;
                        assert_eq!(map.pass_type(col, 17), 2);
                    }
                    peer.objects.receive_destroy(id)?;
                    peer.objects.receive_destroy(id)?;
                    peer.update(now + 1, &Default::default(), Some(map))?;
                    for player in [&mut p, &mut peer] {
                        assert!(player.objects.instances.iter().all(|o| o.dead));
                        let mut tails = player
                            .objects
                            .effects
                            .iter()
                            .filter(|e| e.path.ends_with("eg-ball-end.ani"));
                        let end = tails.next().context("missing bead end")?;
                        assert!(end.independent && tails.next().is_none());
                        assert_eq!((end.position, end.right), (point, right));
                    }
                    assert!(
                        !peer
                            .objects
                            .take_messages()
                            .iter()
                            .any(|m| m.opcode == DESTROY_OBJECT)
                    );
                    return Ok(());
                }
                _ => {}
            }
        }
    }
    anyhow::bail!("missing collision {right} {distance} {birth:?}")
}

/// 左右各覆盖裸图越界、合入门区后撞墙、站在出口前直接生于图外三种情况。
#[test]
fn bead_room_bounds() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let (base, room) = lorien(&a)?;
    for right in [false, true] {
        shoot(&a, &base, right, 210, false)?;
        shoot(&a, &room, right, 300, true)?;
        shoot(&a, &room, right, 130, false)?;
    }
    Ok(())
}
