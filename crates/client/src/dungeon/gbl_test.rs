use super::*;
use crate::{
    audio::{AudioProcessor, RATE, SceneAudio},
    canvas::Canvas,
    font::Font,
};

/// 通过普通选图和 MAP 声明重建 GBL 教阿拉德分部首图，逐只消隐对比同帧像素。
#[test]
fn gbl_entrance_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut dungeon, mut active) =
        super::super::room_fixture_test::setup_monsters(&mut assets, 0, 1, (9, 110))?;
    let mut font = Font::new(assets.font()?)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (rows, _) = maps.monster_rows(&dungeon.entry, 13001, 1, 10000, &[])?;
    let room = dungeon.entry.loading_room()?;
    assert_eq!(room.map_index, 13001);
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    data.monsters = rows;
    let mut battle = Battle::load(&assets.pvf, &maps, room, false, 0)?;
    battle.install_control(active.actor_id, None, 0);
    dungeon.combat.battle = battle;
    assert_eq!(dungeon.combat.battle.monsters.len(), 5);
    dungeon.world.follow_world([320, 320]);
    for now in [0, 2016, 3024, 3966] {
        if now == 2016 {
            assert!(
                active
                    .player
                    .runtime
                    .teleport(dungeon.world.collision_map(), [357, 290, 0])
            );
        }
        dungeon.combat.battle.update(
            &mut active.player,
            dungeon.world.collision_map(),
            now,
            &[],
        )?;
        // 和战斗场景一样从怪物自身取声。帧号 1 跨越时每个实例各出声一次，位置取自本帧。
        let mut expected = dungeon
            .combat
            .battle
            .monsters
            .iter()
            .map(|m| (m.identity(), m.position()[0]))
            .collect::<Vec<_>>();
        let mut voices = Vec::new();
        let mut audio = SceneAudio::default();
        for (id, x, group, sound) in dungeon.combat.battle.take_object_audio() {
            if sound == Some("BELIEVER_FIND_01") {
                voices.push((id, x));
                audio.object_sound_group(id, x, group, sound);
            }
        }
        if now == 3024 {
            expected.sort_unstable();
            voices.sort_unstable();
            assert_eq!(voices, expected);
            let mut mixer = AudioProcessor::open(&root)?;
            for command in audio.drain() {
                mixer.apply(command)?;
            }
            let mut samples = vec![[0.; 2]; RATE as usize];
            mixer.mix(&mut samples)?;
            assert!(samples.iter().flatten().any(|s| s.abs() > 0.001));
        } else {
            assert!(voices.is_empty());
        }
        let mut scene = dungeon.scene(&mut assets, &mut font, &mut active)?;
        let mut with = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut with)?;
        for m in &dungeon.combat.battle.monsters {
            assert_eq!(m.info.monster_index, 61101);
            assert_eq!(m.position()[2], 0);
            assert_eq!(
                m.layers()[m.body_layer()].ends_with("/comein.ani"),
                now < 3966
            );
            let [owner, id] = m.identity();
            let body = scene.find(&format!("mob-{owner}-{id}-{}", m.body_layer()))?;
            scene.set_alpha(body, 0)?;
            let mut without = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut without)?;
            assert!(
                with.pixels != without.pixels,
                "首图怪物 {id} 在 {now} 毫秒不可见"
            );
            scene.set_alpha(body, m.alpha())?;
        }
    }
    Ok(())
}
