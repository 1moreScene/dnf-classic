//! 单人修炼使用副本首房的场景和通行区。场地保留地下城角色和装备数值。
use super::*;
use crate::game_ui::training::Training;
use dnf_game::character::movement::MovementDirection;

impl DungeonScene {
    /// 后台预读与实际装载共用相同的战斗清单，新增图集只在原装载处登记。
    pub(crate) fn training_manifests(assets: &Assets) -> [Vec<&'static str>; 2] {
        let map = assets.missing_manifests(&[MAP_RESOURCES]);
        let mut battle = assets.missing_manifests(&[
            BATTLE_RESOURCES,
            combat::COMBAT_RESOURCES,
            &["town-area-resources.json", "passive-special-resources.json"],
        ]);
        battle.retain(|name| !map.contains(name));
        [map, battle]
    }

    /// 没有迷宫、没有决斗席位的本地练习场不进入频道结算。
    pub(crate) fn training(&self) -> bool {
        self.entry.is_arena() && self.pvp.is_none()
    }

    /// 用 MAP 的通行区安置角色，沿用普通战斗地图的预载与宽屏处理。
    pub(crate) fn load_training(
        assets: &mut Assets,
        catalog: &MapCatalog,
        active: &mut ActiveCharacter,
        character: Character,
        map_id: u16,
        now: i32,
    ) -> Result<Self> {
        // 角色只在这张练习地图内存在。沿用无库存的技能使用路径，保留无色技通知及 MP 消耗。
        active.player.usage.has_inventory = false;
        MapScene::mount_dungeon(assets)?;
        let map = catalog.maps.get(&map_id).context("missing practice map")?;
        // 只保留地形、场景动画和音乐，房门、可破坏物和任务机关不进入练习场。
        let mut stage = map.map.clone();
        stage.passive_objects.clear();
        stage.dungeon.special_passive_objects.clear();
        let mut world = MapScene::load(assets, map.path.clone(), stage, vec![], None)?;
        if crate::town::mobile::active() {
            world.enable_mobile_view(assets)?;
            world.prepare_trimmed_backdrop(assets)?;
        }
        // 练习从场地中部开始，避开原来靠近出口或底部快捷栏的入场点。实际落点由地图通行检查修正。
        let [w, h] = active.player.runtime.footprint;
        let middle = world.collision_map().tiles.len() as i32 * crate::town::TILE_WIDTH / 2;
        let area = [
            middle - w / 2,
            crate::town::WORLD_Y_OFFSET * 2 - h / 2,
            w,
            h,
        ];
        let entry = DungeonEntry::training(
            map_id,
            world.collision_map().clone(),
            area,
            character.level,
            world.shadow_type,
        );
        Self::load_battle(
            assets,
            entry,
            catalog,
            active,
            character,
            now,
            0,
            Some((None, world)),
        )
    }

    /// 返回已经装入的房间编号，区分下拉框预选与生效的地图。
    pub(crate) fn training_map_id(&self) -> Option<u16> {
        self.entry.room().map(|r| r.map_index)
    }

    /// 当前面板仅决定新对象的模板、等级、类型和出生生命，已在场的对象保持原值。
    pub(crate) fn summon_target(
        &mut self,
        assets: &Assets,
        active: &ActiveCharacter,
        ui: &mut Training,
        uid: u16,
        now: i32,
    ) -> Result<()> {
        ensure!(self.training(), "training target outside practice");
        let room = self.entry.room().context("missing practice room")?;
        let player = &active.player.runtime;
        let [x, y, _] = player.position();
        let step = if player.resources.facing == MovementDirection::Left {
            -player.footprint[0]
        } else {
            player.footprint[0]
        };
        let target = self.combat.battle.spawn_training_monster(
            &assets.pvf,
            room,
            ui.target(uid),
            [x, y],
            step,
            now,
        )?;
        target.configure_training(ui.conditions(), ui.health_percent());
        if let Some(status) = ui.status {
            target.training_status(player, status, now)?;
            // 仅成功安装后消耗下一次召唤的选择，已有对象继续持有各自的异常槽。
            ui.status = None;
        }
        Ok(())
    }

    /// 清除敌方目标及头顶气泡、屏幕血条，保留角色和我方召唤物。
    pub(crate) fn clear_training_targets(&mut self) {
        self.combat.battle.monsters.retain(|m| !m.hostile);
        self.combat.battle.target_hit = None;
        self.combat.monster_balloons.clear();
        self.combat.gauge = None;
    }

    /// 练习时使用当前装备、属性和技能的上限，死亡后在本地恢复。
    pub(crate) fn training_character(
        &mut self,
        pvf: &dnf_pvf::Archive,
        actor: &mut ActiveCharacter,
        ui: &Training,
        wall: i32,
    ) -> Result<()> {
        if actor
            .projection
            .sync_training(&mut actor.player.runtime.attributes, ui.bonuses())?
        {
            actor.player.on_attributes_changed(true, false)?;
        }
        if actor.player.runtime.hp.dead {
            self.status_hud.reset_life();
            // 本地练习没有频道通知，优先消费本场临时药效，再沿用普通练习的自动重置。
            if actor.effects.holy_blessing_remaining(actor.player.runtime.resources.now_ms).is_some() {
                actor.revive_in_dungeon(pvf, self.local_seat.unwrap_or_default(), 3)?;
            } else {
                actor.player.revive(1)?;
            }
        }
        if ui.hp != 0 || ui.mp != 0 {
            let [hp, mp] = actor.status().gauges()?;
            if ui.hp != 0 {
                actor
                    .player
                    .runtime
                    .assign_hp(Training::gauge_value(hp.maximum, ui.hp), true);
            }
            if ui.mp != 0 {
                actor.player.usage.mp.value = Training::gauge_value(mp.maximum, ui.mp);
            }
        }
        if ui.cooldown {
            for skill in actor.player.runtime.skills.skills.values_mut() {
                // 561440 的 -1 代表动作尚未解锁。只清除已经开始计时的冷却。
                if skill.remaining_cool_time(wall) > 0 {
                    skill.set_cool_time(0, wall);
                }
            }
        }
        for m in &mut self.combat.battle.monsters {
            m.training_rates(ui.critical, ui.accuracy);
        }
        Ok(())
    }

    /// 消耗、耐久、掉落和命中留在这次练习里，不发往城镇频道或其他队员。
    pub(crate) fn finish_training_frame(
        &mut self,
        actor: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        if self.materials.take_request().is_some() {
            self.material_result(actor, pvf, true)?;
        }
        let mut packets = actor.drain_notifications();
        packets.append(&mut self.outgoing);
        self.submit_frame(actor, &mut packets)?;
        self.commands.clear();
        // 训练没有自然换房，已结束死亡表现的地图怪物不能长期占用模板、动画和身份。
        self.combat.battle.retire_training_targets();
        let states = &mut actor.player.runtime.resources.statuses;
        states.outgoing_shakes.clear();
        states.outgoing.clear();
        states.durability_requests.clear();
        Ok(())
    }
}

/// 在四张练习地图上创建实际角色、怪物和原生控件，检查宽屏收起及展开布局。
#[test]
fn training_design() -> Result<()> {
    use crate::{
        canvas::Canvas,
        font::Font,
        game_ui::{GameUi, training::Training},
    };
    use std::path::Path;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    assets.mount_swordman()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let (base, mut actor) =
        benchmark_room::setup_level(&mut assets, 0, 0, benchmark_room::LORIEN, 27675, 60)?;
    let mut character = base.view.character.clone();
    character.name = "阿拉德".into();
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut settings = Training::load(&mut assets, &maps, character.level)?;
    let ui = GameUi::default();
    for i in 0..4 {
        settings.map = i;
        settings.monster = [2, 0, 3, 4][i];
        settings.rank = [2, 1, 0, 2][i];
        settings.state = 1;
        settings.counter = true;
        let mut room = DungeonScene::load_training(
            &mut assets,
            &maps,
            &mut actor,
            character.clone(),
            settings.map_id(),
            0,
        )?;
        room.summon_target(&assets, &actor, &mut settings, 1, 0)?;
        assert!(room.combat.battle.gauge_reference_hp > 0);
        let target = &room.combat.battle.monsters[0];
        assert_eq!(target.info.monster_type, [3, 1, 0, 3][i]);
        assert_eq!(target.info.monster_level, 60);
        for (suffix, open, conditions) in [
            ("settings", true, false),
            ("conditions", true, true),
            ("combat", false, false),
        ] {
            settings.expanded = open;
            settings.conditions = conditions;
            let mut s = room.scene(&mut assets, &mut font, &actor)?;
            ui.build_with_dungeon(
                &mut s,
                &mut assets,
                &mut font,
                &character,
                Some(&actor.status()),
                Some(&room),
                |s, a, f| settings.draw(s, a, f),
            )?;
            assert_eq!(s.find("training:rank").is_ok(), open);
            assert_eq!(s.find("training:kind").is_ok(), conditions);
            if !open {
                let button = s.state(s.find("training:open")?)?;
                let view = s.screen_view();
                assert_eq!(
                    button.position,
                    [
                        view.left + view.width
                            - assets.sprite(crate::layout::COMMON, 90)?.canvas[0]
                            - 10,
                        25
                    ]
                );
            }
            s.render(&mut assets, &mut font, &mut canvas)?;
            if let Some(dir) = std::env::var_os("DNF_TRAINING_PREVIEW") {
                canvas
                    .save(&Path::new(&dir).join(format!("{}-{suffix}.png", settings.map_id())))?;
            }
            // 单房只显示标题横幅，绝不能将同帧的地图圆框一起画出。
            room.draw_minimap(&mut s, &mut assets, &actor, ui.minimap_value)?;
            let banner = s.find("dungeon-title")?;
            assert_eq!(s.visual_clips[&banner.index()][3], 23);
            assert!(s.find("dungeon-map-toggle").is_err());
            assert!(s.find("minimap-player").is_err());
        }
    }
    Ok(())
}

/// 在同一实际道场逐个载入地图精英、领主和绿名怪，检查召唤及首帧所需的资源。
#[test]
fn training_roster() -> Result<()> {
    use crate::{canvas::Canvas, font::Font, game_ui::GameUi};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    assets.mount_swordman()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let (base, mut actor) =
        benchmark_room::setup_level(&mut assets, 0, 0, benchmark_room::LORIEN, 27675, 60)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut settings = Training::load(&mut assets, &maps, 60)?;
    let mut room = DungeonScene::load_training(
        &mut assets,
        &maps,
        &mut actor,
        base.view.character.clone(),
        settings.map_id(),
        0,
    )?;
    let mut failures = Vec::new();
    let mut table = String::from("monster_index\tmonster_type\t名称\n");
    let mut counts = [0; 4];
    let mut seen = std::collections::BTreeSet::new();
    for (i, (id, kind, name)) in settings.target_rows().into_iter().enumerate() {
        assert!(seen.insert(id), "duplicate monster {id}");
        counts[usize::from(kind)] += 1;
        table.push_str(&format!("{id}\t{kind}\t{name}\n"));
        settings.choose_monster(i);
        let result = (|| -> Result<()> {
            let mut panel = room.scene(&mut assets, &mut font, &actor)?;
            settings.draw(&mut panel, &mut assets, &mut font)?;
            room.summon_target(&assets, &actor, &mut settings, i as u16 + 1, 0)?;
            let m = room
                .combat
                .battle
                .monsters
                .last()
                .context("missing summoned monster")?;
            ensure!(
                m.info.monster_index == id && m.info.monster_type == kind,
                "wrong identity"
            );
            let mut scene = room.scene(&mut assets, &mut font, &actor)?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            Ok(())
        })();
        if let Err(e) = result {
            eprintln!("FAILED_MOB {id} {name} {e:#}");
            failures.push(id);
        }
        room.clear_training_targets();
    }
    // Citris-60 当前 MAP 与 monster.lst 的去重计数。防止漏掉条件怪、精英或绿名。
    assert_eq!(counts, [128, 8, 0, 73]);
    if let Some(dir) = std::env::var_os("DNF_TRAINING_PREVIEW") {
        std::fs::write(std::path::Path::new(&dir).join("monsters.tsv"), table)?;
    }
    ensure!(failures.is_empty(), "failed training targets {failures:?}");
    Ok(())
}
