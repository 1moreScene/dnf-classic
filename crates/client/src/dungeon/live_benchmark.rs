//! 复杂首房实时时钟测试。只替换服务器的布怪和命中来源，逐帧驱动战斗和绘制。
use super::*;
use crate::{canvas::Canvas, font::Font, game_ui::GameUi, window::Controller};
use dnf_game::{
    character::{action_entry::ActionEntryEnvironment, motion_player::AttackSelection},
    collision::CollisionBox,
    combat::hit_dispatch::quantize_hit_contact,
};
use dnf_protocol::{dungeon::Notification, peer::HitPacket};
use std::time::Instant;

struct Battle {
    room: DungeonScene,
    active: ActiveCharacter,
    ui: GameUi,
    now: u64,
    waves: usize,
    hits: usize,
    updates: usize,
    simulation: u128,
    composition: u128,
    min_mobs: usize,
    min_layers: usize,
}

impl Controller for Battle {
    /// 使用前台游戏的垂直同步和输入策略。
    fn game_keyboard(&self) -> bool {
        true
    }

    /// 逐帧更新怪物 AI、伤害、场景和命中动画，全部计入墙钟时间。
    fn update(&mut self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<bool> {
        let start = Instant::now();
        self.now += scene.elapsed_ms;
        let now = self.now as i32;
        let room = &mut self.room;
        let burst = room.combat.impacts.len() == 0;
        if burst {
            let battle = &mut room.combat.battle;
            ensure!(
                battle.monsters.len() == 40 && battle.monsters.iter().all(|m| m.hp > 0),
                "场上不足40只活怪"
            );
            // 按同一次攻击登记四属性，从 0x13 接收入口执行每只怪的伤害、受击与特效。
            let player = &mut self.active.player;
            let attacker = player.runtime.network_identity.context("没有攻击者编号")?;
            let resources = &mut player.runtime.resources;
            let handle = resources.load_attack(&assets.pvf, AttackSelection::Normal(0))?;
            resources.install_attack_info(handle)?;
            let attack = &mut resources.motions.attack;
            attack.elemental_properties = (0..4).collect();
            attack.weapon_damage_apply = true;
            attack.hit_attack_type = 1;
            attack.attack_direction = 0;
            attack.blood = true;
            let base = battle.effects.len();
            for i in 0..40 {
                let m = &battle.monsters[i];
                let hp = m.hp;
                let [x, y, z] = m.position();
                let (contact_x_bits, contact_remaining) =
                    quantize_hit_contact(CollisionBox::from_bounds([x - 2, y, z, 5, 3, 21]));
                let packet = HitPacket {
                    attacker,
                    target: m.identity(),
                    contact_x_bits,
                    contact_remaining,
                    stuck: false,
                    random_seed: (self.waves * 40 + i) as u16,
                };
                ensure!(battle.receive_hit(player, packet)?, "怪物 {i} 拒绝命中");
                let m = &mut battle.monsters[i];
                ensure!(m.hp < hp && m.hp > 0, "怪物 {i} HP {hp} -> {}", m.hp);
                // 每次已经执行伤害和受击反馈，只补回试验怪物的血量，以便下一波使用相同对象。
                m.hp = hp;
            }
            ensure!(
                battle.effects[base..]
                    .iter()
                    .filter(|e| e.element_mask == 0x1e0)
                    .count()
                    == 40,
                "四属性命中不足 {:?}",
                battle.effects[base..].first().map(|e| e.element_mask)
            );
            self.waves += 1;
        }
        room.update(
            assets,
            &mut self.active,
            now,
            self.now,
            true,
            &mut scene.audio,
            &mut self.ui,
        )?;
        if burst {
            self.min_layers = self.min_layers.min(room.combat.impacts.len());
            ensure!(
                room.combat.impacts.len() >= 480,
                "首帧命中层数不足 {}",
                room.combat.impacts.len()
            );
        }
        // 仅探针在伤害结算之后恢复角色 HP，保持怪物攻击和受击行为，不复活死亡角色。
        let actor = &mut self.active.player.runtime;
        let max = actor.attributes.integer("[hp max]")?;
        if !actor.hp.dead && actor.hp.value < max {
            self.hits += 1;
            actor.hp.value = max;
        }
        self.ui
            .hud
            .update_gauges(now, self.active.status().gauges()?, None)?;
        self.ui.hud.update_sp(self.now, None)?;
        room.update_balloons(self.now);
        room.commands.clear();
        scene
            .audio
            .actor(u32::from(self.active.actor_id), &mut self.active.player);
        self.simulation += start.elapsed().as_nanos();
        let compose = Instant::now();
        let mut next = room.scene(assets, font, &self.active)?;
        // 与单人副本相同的怪物血条、评分、快捷栏、聊天和技能槽。
        room.draw_monster_hp(&mut next, assets, font)?;
        room.draw_score(
            &mut next,
            assets,
            font,
            self.active.player.runtime.resources.now_ms,
        )?;
        self.ui.build_with_dungeon(
            &mut next,
            assets,
            font,
            &room.view.character,
            Some(&self.active.status()),
            Some(room),
            |_, _, _| Ok(()),
        )?;
        next.update_skill_slots(&mut self.active.player)?;
        next.audio.inherit(&mut scene.audio);
        next.inherit_pointer_input(scene);
        *scene = next;
        self.composition += compose.elapsed().as_nanos();
        self.updates += 1;
        let mobs = scene
            .document()
            .controls
            .iter()
            .filter(|c| c.name.starts_with("mob-"))
            .count();
        self.min_mobs = self.min_mobs.min(mobs);
        Ok(false)
    }
}

impl Drop for Battle {
    /// 输出实际场景负载与累计耗时，不在帧循环中写盘。
    fn drop(&mut self) {
        let n = self.updates.max(1) as u128;
        eprintln!(
            "battle={}",
            serde_json::json!({
                "map":self.room.world.map_path,"updates":self.updates,"waves":self.waves,"elapsed_ms":self.now,
                "min_mobs":self.min_mobs,"min_layers":self.min_layers,"simulation_ns":self.simulation/n,"composition_ns":self.composition/n,
                "hp_restores":self.hits,"received_hits":self.room.combat.battle.received_hits,"player_dead":self.active.player.runtime.hp.dead
            })
        );
    }
}

/// 使用真实首房的怪物模板，在与固定快照测试一致的 8×5 位置建怪。
pub fn run_battle_benchmark() -> Result<()> {
    ensure!(
        std::env::var_os("DNF_FRAME_PROFILE").is_some(),
        "须指定帧统计文件"
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    // 独立的 probe 可执行文件不带 cfg(test)，装入战场前先启用桌面宽屏投影。
    let canvas = Canvas::desktop()?;
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut active) =
        benchmark_room::setup_monsters(&mut assets, 0, 1, benchmark_room::ASTRAY_THIEF)?;
    // 在测试房间给角色预留 40 怪同时攻击的血量，仍然走正常受击与状态更新。
    let r = &mut active.player.runtime;
    let hp = r.attributes.integer("[hp max]")?;
    r.attributes.set_base("[hp max]", hp * 40)?;
    r.hp.value = r.attributes.integer("[hp max]")?;
    r.damage.clock = dnf_game::character::damage::system_milliseconds;
    room.await_finish()?;
    room.confirm(
        &assets,
        &MapCatalog::load(&assets.pvf)?,
        &Notification::FinishLoading.frame()?,
        0,
    )?;
    ensure!(room.ready());
    let battle = &mut room.combat.battle;
    let mut info = battle.monsters.remove(0).info;
    info.is_box_monster = 1;
    for i in 0..40 {
        let [x, y] = room
            .world
            .ground_position([68 + 72 * (i % 8), 80 + 86 * (i / 8)]);
        info.monster_unique_id = 10000 + i as u16;
        battle.release_box_monster(
            &assets.pvf,
            room.entry.room().unwrap(),
            info.clone(),
            [x, y, 0],
            0,
        )?;
    }
    let first = room.scene(&mut assets, &mut font, &active)?;
    let flow = Battle {
        room,
        active,
        ui: GameUi::default(),
        now: 0,
        waves: 0,
        hits: 0,
        updates: 0,
        simulation: 0,
        composition: 0,
        min_mobs: usize::MAX,
        min_layers: usize::MAX,
    };
    let hidden = !std::env::args().any(|a| a == "--visible");
    crate::window::open_controlled(
        assets,
        font,
        first,
        canvas,
        hidden,
        None,
        Some(Box::new(flow)),
    )?;
    Ok(())
}
