//! 基础动作的独立本地验证入口；直接驱动实际角色，不改变正式城镇的可用动作。
use crate::{
    assets::Assets, canvas::Canvas, font::Font, scene::Scene, town::TownScene, window::Controller,
};
use crate::{
    game_ui::{GameUi, PlayerStatus},
    scene::EventKind,
};
use anyhow::{Context, Result, bail};
use dnf_game::{
    character::{input::CharacterInputBindings, movement::MovementDirection},
    input::{BindingInputContext, keyboard_index},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::Character;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::PathBuf};

pub(crate) use crate::actor_view::ActorView as TestAppearance;
#[cfg(test)]
mod at_ranger_cut;
#[cfg(test)]
mod priest_physical;
#[cfg(test)]
mod at_ranger_touch;
#[cfg(test)]
mod gunner_launcher_laser_touch;
#[cfg(test)]
mod launcher_satellite;
#[cfg(test)]
mod gunner;
#[cfg(test)]
mod at_ranger_sonic;
impl TestAppearance {
    /// 创建、重置、双方受击全部复用相同的主体与装备碰撞安装过程。
    fn load(
        assets: &mut Assets,
        job: u8,
        slot: u16,
        position: [f32; 3],
        now: i32,
    ) -> Result<(PlayerCharacter, Self)> {
        let catalog = assets.equipment()?;
        let bonuses = dnf_game::character::equipment::EquipmentRules::load(&assets.pvf)?.collect(
            &assets.pvf,
            &catalog,
            job,
            &[],
        )?;
        let mut actor =
            PlayerCharacter::load_job(&assets.pvf, job, position, bonuses.weapon_index()?, now, 1, 0)?;
        bonuses.apply(&mut actor.runtime.attributes)?;
        bonuses.install_attacks(&mut actor.runtime.resources);
        actor.refresh_attributes()?;
        actor.runtime.resources.motions.advance(now)?;
        let character = Character {
            slot,
            name: "动作测试".into(),
            job,
            growth: 0,
            level: 1,
            pvp_grade: 0,
            appearance: dnf_protocol::default_appearance(job)?,
        };
        let view = Self::prepare(assets, &mut actor, character)?;
        Ok((actor, view))
    }
}
pub struct ActionTest {
    pub actor: PlayerCharacter,
    hit: Option<crate::hit_test::HitTest>,
    deterministic: bool,
    world: TownScene,
    appearance: TestAppearance,
    devices: BindingInputContext,
    bindings: CharacterInputBindings,
    reset: bool,
    close: bool,
}

/// 原回旋到瞬踢残影在两档、两方向进入正式装备绘制链，逐帧核对全量与局部重绘。
#[cfg(test)]
#[test]
fn noirpera_apc_melee_render()->Result<()> {
    use dnf_game::character::{StateRequest,state::CharacterState};
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets=Assets::open(&root)?;
    assets.mount("dungeon-noirpera-apc-resources.json")?;
    let mut font=Font::new(assets.font()?)?;
    for job in [2,5] {
        for quality in [1,2] {
            for direction in [MovementDirection::Left,MovementDirection::Right] {
                let mut game=ActionTest::load(&mut assets,job)?;
                let position=game.actor.runtime.position().map(|v|v as f32);
                let mut actor=PlayerCharacter::load_job(&assets.pvf,job,position,0,0,60,1)?;
                actor.install_skills(&assets.pvf,&[[3,20],[7,20],[32,1]])?;
                actor.runtime.resources.facing=direction;
                actor.particles.quality=quality;
                actor.update(0,&Default::default(),None)?;
                let mut character=game.appearance.character.clone();character.level=60;
                game.appearance=TestAppearance::prepare(&mut assets,&mut actor,character)?;
                game.actor=actor;
                use dnf_game::jobs::gunner::GunnerState;
                for (state,arguments) in [(GunnerState::Windmill,vec![3]),(GunnerState::FastKnee,vec![])] {
                    game.actor.receive_state(&StateRequest {state:CharacterState::for_job(state),
                        arguments,priority:0,sent:false})?;
                }
                let mut retained=Canvas::mobile()?;
                let mut drawn=false;
                for now in (1..801).step_by(16) {
                    game.actor.update(now,&Default::default(),None)?;game.actor.apply_local_notifications()?;
                    let mut scene=game.scene(&mut assets,&mut font)?;
                    drawn|=scene.document.controls.iter().any(|c|c.name.starts_with("actor-afterimage-"));
                    retained.begin_frame();scene.render_frame(&mut assets,&mut font,&mut retained)?;retained.finish_frame();
                    let mut full=Canvas::mobile()?;scene.render(&mut assets,&mut font,&mut full)?;
                    assert!(full.pixels==retained.pixels,"job {job} quality {quality} {direction:?} at {now}");
                }
                assert!(drawn,"residual frames never reached renderer");
            }
        }
    }
    Ok(())
}
/// 独立爆头两层经过实际命中、地图引用排序和正式像素绘制，左右朝向与局部重绘共用同一场景。
#[cfg(test)]
#[test]
fn noirpera_apc_headshot_render()->Result<()> {
    use dnf_game::character::{StateRequest,state::CharacterState};
    use dnf_pvf::ui::Parameters;
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets=Assets::open(&root.join("dnf-client"))?;
    assets.mount("dungeon-noirpera-apc-resources.json")?;
    let mut font=Font::new(assets.font()?)?;
    for job in [2,5] {for right in [false,true] {
        let mut game=ActionTest::load(&mut assets,job)?;
        let position=game.actor.runtime.position().map(|v|v as f32);
        let mut actor=PlayerCharacter::load_job(&assets.pvf,job,position,0,0,60,1)?;
        actor.install_skills(&assets.pvf,&[[5,16]])?;
        actor.runtime.resources.facing=if right {MovementDirection::Right}else{MovementDirection::Left};
        actor.skill_environment.modifier.ai=Some(Default::default());
        let mut character=game.appearance.character.clone();character.level=60;
        game.appearance=TestAppearance::prepare(&mut assets,&mut actor,character)?;game.actor=actor;
        game.enable_hit_target(&mut assets,0,true,0)?;
        let hit=game.hit.as_mut().unwrap();
        hit.target.runtime.physics.axes[0].position=position[0]+if right {140.}else{-140.};
        hit.target.runtime.hp.value=100000;
        game.actor.update(0,&Default::default(),None)?;
        game.actor.receive_state(&StateRequest{state:CharacterState::for_job(dnf_game::jobs::gunner::GunnerState::NormalAttackSkill),arguments:vec![1,5],priority:0,sent:false})?;
        let mut retained=Canvas::mobile()?;
        let mut drawn=false;let mut ended=false;
        for now in (1..801).step_by(16) {
            game.actor.update(now,&Default::default(),None)?;game.actor.apply_local_notifications()?;
            let hit=game.hit.as_mut().unwrap();hit.update(now,game.world.collision_map())?;
            hit.check_attack(&mut game.actor,game.world.collision_map())?;
            let target=&hit.target;
            let mut scene=game.world.scene_with_layers(&mut assets,
                &[game.actor.runtime.position()[1],target.runtime.position()[1]],
                |_|dnf_pvf::town::Layer::Normal,
                |i|if i==0 {game.actor.runtime.network_identity}else{target.runtime.network_identity},
                [(&game.appearance,&game.actor),(&hit.appearance,target)],[],[],
                |scene,assets,i|if i==0 {game.appearance.draw_in_map(scene,assets,&game.world,&game.actor,true)}
                    else {hit.appearance.draw_in_map(scene,assets,&game.world,target,false)})?;
            let effect=|name:&str|scene.document.controls.iter().position(|c|matches!(c.parameters(),Ok(Parameters::Animation{path}) if path.ends_with(name)));
            if let (Some(down),Some(up))=(effect("/headshotmonsterdown.ani"),effect("/headshotmonsterup.ani")) {
                let target_layers=scene.document.controls.iter().enumerate().filter(|(_,c)|c.name.starts_with("appearance-1-")).map(|(i,_)|i).collect::<Vec<_>>();
                assert!(!target_layers.is_empty());assert!(down<target_layers[0]);assert!(up>*target_layers.last().unwrap());drawn=true;
            }else if drawn {ended=true;}
            retained.begin_frame();scene.render_frame(&mut assets,&mut font,&mut retained)?;retained.finish_frame();
            let mut full=Canvas::mobile()?;scene.render(&mut assets,&mut font,&mut full)?;
            assert!(full.pixels==retained.pixels,"HeadShot job{job} right{right} t{now}");
            if drawn && !ended && now%64==1 {
                let path=root.join(format!("artifacts/noirpera/headshot-{job}-{right}-{now}.png"));
                if path.exists() {std::fs::remove_file(&path)?;}
                full.save(&path)?;
            }
        }
        assert!(drawn);assert!(ended);
    }}
    Ok(())
}
/// 回放直接读取当前攻击副本，便于区分技能弹、普通末发与角色本体。
fn attack_data(info: &dnf_game::attack::AttackInfo) -> Value {
    json!({"bonus":info.damage_bonus,"fixed":info.damage,"push":info.push_aside,"lift":info.lift_up})
}
impl ActionTest {
    /// 以当前 CHR 初始职业和原默认装备创建隔离验证，不读取或改写账号存档。
    pub fn load(assets: &mut Assets, job: u8) -> Result<Self> {
        for manifest in [
            "character-resources.json",
            "appearance-resources.json",
            "job-resources.json",
            "initial-skill-resources.json",
            "gunner-skill-resources.json",
            "gunner-spitfire-resources.json",
            "gunner-ranger-shot-resources.json",
            "gunner-ranger-awakening-resources.json",
            "gunner_ranger_rapid-resources.json",
            "at_spitfire-resources.json",
            "gunner-mechanic-resources.json",
            "at_mechanic-resources.json",
            "gunner-ranger-hawk-resources.json",
            "at_ranger_sonic-resources.json",
            "priest_common-resources.json",
            "priest_awakening-resources.json",
            "crusader-blessings-resources.json",
            "priest-protection-resources.json",
            "priest_monk-resources.json",
            "priest_area-resources.json",
            "at_ranger-resources.json",
            "at_ranger_dance-resources.json",
            "gunner-launcher-resources.json",
            "at_launcher-resources.json",
            "fighter-skill-resources.json",
            "nen-skill-resources.json",
            "striker-skill-resources.json",
            "brawler-skill-resources.json",
            "exorcist-resources.json",
            "grappler-resources.json",
            "grappler-storm-resources.json",
            "throw-resources.json",
            "common-skill-resources.json",
            "town-resources.json",
            "town-object-resources.json",
            "town-player-resources.json",
            "character-action-resources.json",
        ] {
            assets.mount(manifest)?;
        }
        if job == 4 {
            // 施法、落雷、觉醒及驱魔粒子与房间使用相同来源图集。
            for name in [
                "dungeon-monster-objects", "equipment-apc", "crusader-attacks",
                "passive-special", "bloodcolumn", "elementalist", "dungeon-noirpera-apc",
                // 蓝拳转职层、极速飓风拳和地形粒子在正式场景由其他清单持有。
                "career", "witch", "dungeon-vehicle",
            ] {
                assets.mount(&format!("{name}-resources.json"))?;
            }
        }
        if matches!(job, 2 | 5) {
            // LaserRifleFullCharge 的两套 ANI 复用鬼斩图集。
            assets.mount("ghost-resources.json")?;
            // 22204 的火焰图集由正式房间的召唤物清单持有，离屏场景同样挂载。
            assets.mount("summoner-resources.json")?;
            // 火焰、手雷、机器人共用正式房间已挂载的动作和怪物资源，不在职业包重复收录。
            for manifest in ["dungeon-monster-actions-resources.json","dungeon-monster-objects-resources.json",
                "dungeon-monsters-resources.json","dungeon-death-actions-resources.json","equipment-effect-resources.json"] {
                assets.mount(manifest)?;
            }
        }
        if job==0 {
            assets.mount_swordman()?;
            // 十字斩的第二层与地下城装备效果共享同一 IMG。
            assets.mount("equipment-effect-resources.json")?;
            assets.mount("town-area-resources.json")?;
        }
        let world = TownScene::load(assets, 1, 1)?;
        let position = [
            f32::from(world.entry.position[0]),
            f32::from(world.entry.position[1]),
            0.,
        ];
        let (actor, appearance) = TestAppearance::load(assets, job, 0, position, 0)?;
        Ok(Self {
            actor,
            hit: None,
            deterministic: false,
            world,
            appearance,
            devices: BindingInputContext::default(),
            bindings: CharacterInputBindings::fixed(),
            reset: false,
            close: false,
        })
    }
    /// 本地没有 SKILL_INFO 通知。按职业执行器已分配的真实槽号绑定 HUD，不重排技能。
    fn local_ui(&self) -> Result<GameUi> {
        let runtime = &self.actor.runtime;
        let mut info = dnf_protocol::skill::SkillInfo::default();
        for (slot, entry) in runtime.skill_input.entries.iter().enumerate() {
            let Some(id) = entry else { continue };
            let skill = runtime
                .skills
                .skills
                .get(id)
                .context("missing local skill")?;
            info.skills
                .push([slot.try_into()?, (*id).try_into()?, skill.level.try_into()?]);
        }
        info.validate()?;
        let mut ui = GameUi::default();
        ui.bind(dnf_protocol::player::PlayerData {
            skill_info: Some(info),
            ..Default::default()
        });
        Ok(ui)
    }
    /// 独立打击验证以角色地面宽度安排初始间距；这是测试布置，不修改任何地图出生数据。
    fn enable_hit_target(
        &mut self,
        assets: &mut Assets,
        now: i32,
        deterministic: bool,
        job: u8,
    ) -> Result<()> {
        let mut position = self.actor.runtime.physics.axes.map(|axis| axis.position);
        position[0] += (self.actor.runtime.footprint[0] * 2) as f32;
        let (mut target, appearance) = TestAppearance::load(assets, job, 1, position, now)?;
        assets.mount("active-status-resources.json")?;
        assets.mount("weakness-resources.json")?;
        assets.mount("active-status-hud-resources.json")?;
        self.actor.runtime.network_identity = Some([0, 1]);
        target.runtime.network_identity = Some([0, 2]);
        target.runtime.resources.facing = MovementDirection::Left;
        target.runtime.resources.motions.advance(now)?;
        let mut hit = crate::hit_test::HitTest::new(
            target,
            appearance,
            dnf_game::combat::damage::DamageRules::load(&assets.pvf)?,
            self.local_ui()?,
        );
        if deterministic {
            // 固定零是自动回放显式时钟输入，不能用于声明原客户端运行时的随机结果。
            hit.clock = || 0;
            hit.target.runtime.damage.clock = || 0;
            self.actor.runtime.damage.clock = || 0;
        }
        self.hit = Some(hit);
        self.deterministic = deterministic;
        Ok(())
    }
    /// 从同一个对象采样实际字段；JSON 仅为命令行自动化输出边界。
    pub fn snapshot(&self) -> Value {
        let base = &self.actor.runtime;
        let mut result = json!({"job":self.appearance.character.job,"z_skill":self.actor.z_skill(),"now_ms":base.resources.now_ms,"state":base.action.state.native_code(),"state_name":format!("{:?}",base.action.state),"jump_phase":base.action.jump_phase.native_code(),
            "position":base.physics.axes.map(|axis|axis.position),"velocity":base.physics.axes.map(|axis|axis.velocity),"facing":base.resources.facing,"jump_mode":base.action.jump_mode.native_code(),
            "speed":base.resources.animation_percent,"state_started_ms":base.resources.state_started_ms,
            "motion":base.resources.motions.current_path(),"frame":base.resources.motions.motion_snapshot().map(|s|s.frame),"attack_index":base.action.attack_index,
            "attack_boxes":base.resources.motions.current_attack_boxes(),
            "attack_state":self.actor.attack_state_code(),"jump_attack_count":base.action.jump_attack_count,"mp":self.actor.usage.mp.value,
            "hp":base.hp.value,"maximum_hp":base.attributes.integer("[hp max]").expect("initialized HP attribute"),"dead":base.hp.dead,
            "z_cooling":base.skills.skills[&self.actor.z_skill()].is_in_cool_time(base.resources.now_ms),"z_cool_end":base.skills.skills[&self.actor.z_skill()].cool_time_end_ms,
            "world_effects":self.actor.objects.effects.iter().map(|e|json!({"path":e.path,"position":e.position,"frame":e.animation.frame,"mirrored":!e.right})).collect::<Vec<_>>(),
            "following":self.actor.effects.following.iter().map(|e|json!({"path":e.path,"offset":e.offset,"frame":e.animation.frame,"mirrored":e.mirrored})).collect::<Vec<_>>(),
            "objects":self.actor.objects.instances.iter().map(|o|json!({
                "id":o.id,"index":o.definition.index,"tail":o.tail().len(),"position":o.position(),
                "frame":o.animation.as_ref().and_then(|v|v.frame),"velocity":o.motion.velocity,
                "hits":o.history.objects,"attack_direction":o.attack.as_ref().map(|a|a.attack_direction),
                "attack_data":o.attack.as_ref().map(attack_data),
                "attached":o.attached.iter().map(|a|a.path.as_str()).collect::<Vec<_>>(),
                "damage_bonus":o.attack.as_ref().map(|a|a.damage_bonus),
                "damage_reaction":o.attack.as_ref().map(|a|a.damage_reaction)
            })).collect::<Vec<_>>(),
            "super_armor":base.hit_damage_type()==1,"frame_damage_type":base.resources.motions.frame_damage_type(),
            "armor_frame":self.actor.effects.body.armor.map(|a|json!({"color":a.color,"scale_delta":a.scale_delta,"hit_offset":a.hit_offset})),
            "cancel_frame":self.actor.effects.body.cancel_frame(base.elapsed_ms()).map(|c|json!({"frame":c.frame,"scale":c.scale,"brightness":c.brightness,"alpha":c.alpha})),
            "paused":base.hit_pause.is_some(),"pause_until":base.hit_pause.map(|p|p.until_ms),"target":self.hit.as_ref().map(|hit|hit.snapshot()),"effects":self.actor.effects.animations.iter().map(|effect|json!({"attached":effect.attached,"frame":effect.animation.frame,"path":effect.path,"scale":effect.scale,"speed":effect.animation.speed_percent})).collect::<Vec<_>>()});
        result["statuses"] = json!(
            base.resources
                .statuses
                .active()
                .map(|(k, s)| (k.name(), &s.instances))
                .collect::<std::collections::BTreeMap<_, _>>()
        );
        result["attack_data"] = attack_data(&base.resources.motions.attack);
        result["failure_offset_x"] = Value::from(self.actor.skill_environment.failure_motion.x);
        result["cooldowns"] = Value::Object(
            base.skills
                .skills
                .values()
                .filter(|skill| skill.is_in_cool_time(base.resources.now_ms))
                .map(|skill| (skill.index.to_string(), Value::from(skill.cool_time_end_ms)))
                .collect(),
        );
        result
    }
    /// 同一采样时刻读取已绘制的槽位，避免重新跑输入或更新冷却。
    fn checkpoint(&self, scene: &Scene) -> Value {
        let mut result = self.snapshot();
        if let Some(hit) = &self.hit {
            result["last_line"] = json!(hit.ui.chatting.last_line());
            result["skill_slots"] = json!(scene.skill_slots.values().collect::<Vec<_>>());
            // 记录实际提交的两次投影和播放器最终帧，供离屏回放对照原绘制入口。
            result["blind_projection"] = json!(
                scene
                    .blind
                    .map(|passes| passes.map(|mask| (mask.origin, mask.factor.to_bits())))
            );
            result["actor_screen"] = json!(
                self.world
                    .screen_position(self.actor.runtime.position(), dnf_pvf::town::Layer::Normal)
            );
            let mut animations = Vec::new();
            for (index, spec) in scene.specs.iter().enumerate() {
                let dnf_pvf::ui::Parameters::Animation { path } = spec else {
                    continue;
                };
                if !path.starts_with("common/activestatus/")
                    && !path.starts_with("common/commoneffect/animation/status_effect/")
                    && !path.starts_with("common/etc/animation/shake")
                {
                    continue;
                }
                if let Some(player) = &scene.players[index] {
                    animations.push(json!({
                        "path": path, "position": scene.states[index].position,
                        "scale": player.visual().scale.map(f32::to_bits),
                    }));
                }
            }
            result["status_draw"] = json!(animations);
        }
        result
    }
    /// 地图排序复用正式绘制器，两个角色与地图物件分别按地面纵坐标插入。
    fn map_scene(&mut self, assets: &mut Assets) -> Result<Scene> {
        let position = self.actor.runtime.position();
        self.world
            .follow([position[0].max(0) as u16, position[1].max(0) as u16]);
        self.map_scene_at_camera(assets)
    }
    /// 已按副本顺序跟随并缩放的视点直接用于所有图层，不在组帧时清除缩放。
    fn map_scene_at_camera(&mut self, assets: &mut Assets) -> Result<Scene> {
        let position = self.actor.runtime.position();
        let mut ys = vec![position[1]];
        if let Some(hit) = &self.hit {
            ys.push(hit.target.runtime.position()[1]);
        }
        let actors = std::iter::once((&self.appearance, &self.actor))
            .chain(self.hit.iter().map(|hit| (&hit.appearance, &hit.target)));
        let groups = actors.clone().map(|(view, actor)| {
            (
                format!("action-test-particle-{}", view.character.slot),
                &actor.particles,
            )
        });
        let mut scene = self.world.scene_with_layers(
            assets,
            &ys,
            |_| dnf_pvf::town::Layer::Normal,
            |index|if index==0 {self.actor.runtime.network_identity} else {self.hit.as_ref().and_then(|h|h.target.runtime.network_identity)},
            actors,
            [],
            groups,
            |scene, assets, index| {
                let (actor, appearance) = if index == 0 {
                    (&self.actor, &self.appearance)
                } else {
                    let hit = self.hit.as_ref().context("hit target missing")?;
                    (&hit.target, &hit.appearance)
                };
                appearance.draw_in_map(scene, assets, &self.world, actor, index == 0)
            },
        )?;
        if let Some(hit) = &self.hit {
            hit.impacts.draw(&mut scene, assets, &self.world)?;
        }
        scene.advance(self.actor.runtime.resources.now_ms as u64);
        self.world.update_object_alpha(&mut scene, assets)?;
        Ok(scene)
    }
    /// 角色、场地与独立物件绘制完成后，再叠加状态栏和操作控件。
    fn scene(&mut self, assets: &mut Assets, font: &mut Font) -> Result<Scene> {
        let position = self.actor.runtime.position();
        let mut scene = self.map_scene(assets)?;
        if let Some(hit) = &mut self.hit {
            hit.status_hud
                .draw(&mut scene, assets, &self.world, &self.actor.runtime, std::iter::empty())?;
            let character = &self.appearance.character;
            let status = PlayerStatus::from_player(character.slot, &self.actor, &hit.rules);
            hit.ui.hud.update_gauges(
                self.actor.runtime.resources.now_ms,
                status.gauges()?,
                None,
            )?;
            hit.ui
                .build(&mut scene, assets, font, character, Some(&status))?;
            scene.update_skill_slots(&mut self.actor)?;
            hit.draw_status_buttons(&mut scene, assets, &self.actor.runtime)?;
        }
        scene.audio.listener = position[0];
        Ok(scene)
    }
}
impl Controller for ActionTest {
    /// 平台物理键先通过公共绑定映射，再交给真实公共指令历史。
    fn physical_key_state(&mut self, key: &str, down: bool) -> Option<bool> {
        if key == "F2" {
            self.reset |= down;
            return Some(true);
        }
        if key == "Escape" {
            self.close |= down;
            return Some(true);
        }
        if let Some(hit) = &self.hit
            && hit.ui.info_key(key, down)
        {
            return Some(true);
        }
        let index = keyboard_index(key)?;
        self.devices.primary.set_key(index, down);
        Some(true)
    }
    /// 失焦清空完整按键快照，避免回到窗口后继续奔跑或攻击。
    fn window_focus(&mut self, focused: bool) {
        self.devices.primary.focus(focused);
        if !focused && let Some(hit) = &self.hit {
            hit.ui.clear_info_input();
        }
    }
    /// 窗口与离屏回放共同执行物理、输入、技能使用及接收后的状态入口。
    fn update(&mut self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<bool> {
        let now = i32::try_from(scene.elapsed_ms).context("action test clock overflow")?;
        let resetting = self.reset;
        if self.reset {
            let target_job = self.hit.as_ref().map(|hit| hit.appearance.character.job);
            let position = [
                f32::from(self.world.entry.position[0]),
                f32::from(self.world.entry.position[1]),
                0.,
            ];
            (self.actor, self.appearance) =
                TestAppearance::load(assets, self.appearance.character.job, 0, position, now)?;
            if self.deterministic {
                self.actor.runtime.damage.clock = || 0;
            }
            scene.audio.stop_objects();
            self.reset = false;
            if let Some(job) = target_job {
                self.enable_hit_target(assets, now, self.deterministic, job)?;
            }
            self.devices.primary.current_scan_codes.clear();
        } else if let Some(hit) = &mut self.hit {
            hit.ui.follow_skill_drag(scene);
            for event in scene.drain_events() {
                match event.kind {
                    EventKind::Selection(index) => hit.select_status(&event.name, index),
                    EventKind::Clicked => hit.click_status(&event.name, &mut self.actor.runtime)?,
                    EventKind::SkillCommandToggled { slot, skill } => {
                        scene.toggle_skill_command(&mut self.actor, slot, skill)?;
                    }
                    EventKind::SkillSlotMoved { from, to } => {
                        if let Some(moves) = hit.ui.skill_moves(&self.actor, from, to) {
                            for slots in moves {
                                hit.ui.move_skill_slot(&mut self.actor, slots)?;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let held = self
            .bindings
            .sample(&mut self.devices, &mut self.actor.runtime, true);
        self.actor
            .set_aim_targets(self.hit.iter().map(|h| &h.target.runtime));
        self.actor
            .update(now, &held, Some(self.world.collision_map()))?;
        if let Some(hit) = &mut self.hit {
            hit.ui.skill_notices(assets, &self.actor)?;
            hit.ui.chatting.update(font, scene.elapsed_ms, true, false)?;
        }
        self.actor.apply_local_notifications()?;
        if let Some(hit) = &mut self.hit {
            hit.update(now, self.world.collision_map())?;
            hit.check_attack(&mut self.actor, self.world.collision_map())?;
            hit.status_attacks(&mut self.actor, &assets.pvf)?;
            let local = self
                .actor
                .runtime
                .network_identity
                .context("missing test actor")?;
            for player in [&mut self.actor, &mut hit.target] {
                hit.impacts
                    .numbers
                    .actor(&mut player.runtime, local, None, &self.world, now);
            }
            hit.advance_effects(assets, now)?;
            // 此配置没有频道和正式角色，禁止把测试效果写入账号。
            for player in [&mut self.actor, &mut hit.target] {
                player.runtime.resources.statuses.outgoing.clear();
                player.runtime.resources.statuses.outgoing_shakes.clear();
                player
                    .runtime
                    .resources
                    .statuses
                    .durability_requests
                    .clear();
            }
        }
        // 粒子消费后剩余的声音交给客户端，场景重建不重放上一帧的通知。
        self.actor.advance_particles(&assets.pvf)?;
        let mut next = self.scene(assets, font)?;
        if self.hit.is_some() {
            if resetting {
                next.inherit_pointer_input(scene);
                // F2 已更换角色和槽位，重置前按下的右键不能封印新角色的技能。
                next.right_pressed = false;
            } else {
                next.inherit_window_input(scene);
            }
        }
        next.audio.inherit(&mut scene.audio);
        next.audio.actor(0, &mut self.actor);
        if let Some(hit) = &mut self.hit {
            next.audio.actor(1, &mut hit.target);
        }
        *scene = next;
        Ok(self.close)
    }
}

/// 独立窗口和 Python 自动化共用输入接口，不使用桌面按键注入。
pub fn run_cli(args: &[String]) -> Result<()> {
    let mut root = PathBuf::from("dnf-client");
    let mut events = None;
    let mut screenshot = None;
    let mut inspect = false;
    let mut smoke = false;
    let mut hit_test = false;
    let mut deterministic = false;
    let mut job = 0u8;
    let mut target_job = None;
    let mut at = 0;
    while at < args.len() {
        match args[at].as_str() {
            "--action-test" => {}
            "--job" => {
                at += 1;
                job = args.get(at).context("missing job number")?.parse()?;
            }
            "--target-job" => {
                at += 1;
                target_job = Some(
                    args.get(at)
                        .context("missing target job number")?
                        .parse::<u8>()?,
                );
            }
            "--hit-test" => hit_test = true,
            "--deterministic" => deterministic = true,
            "--inspect" => inspect = true,
            "--window-smoke" => smoke = true,
            "--assets" | "--events" | "--screenshot" => {
                let value = args
                    .get(at + 1)
                    .context("missing action test option value")?;
                match args[at].as_str() {
                    "--assets" => root = PathBuf::from(value),
                    "--events" => events = Some(PathBuf::from(value)),
                    _ => screenshot = Some(PathBuf::from(value)),
                }
                at += 1;
            }
            other => bail!("unknown action test option {other}"),
        }
        at += 1;
    }
    let mut assets = Assets::open(&root)?;
    if hit_test {
        // 本地打击回放不接收 CHANNELINFO，按 Citris 启动器的年龄验证普通频道的状态绘制。
        use dnf_game::age_type::AgeType;
        assets.age_type = AgeType::from_user_age(AgeType::CITRIS_USER_AGE);
    }
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let mut flow = ActionTest::load(&mut assets, job)?;
    // 92B830(0) 逐次取毫秒。纯动作回放也要遵守显式的 --deterministic，不能仅固定带靶场的射击。
    if deterministic {
        flow.deterministic = true;
        flow.actor.runtime.damage.clock = || 0;
    }
    anyhow::ensure!(
        hit_test || target_job.is_none(),
        "--target-job requires --hit-test"
    );
    if hit_test {
        assets.load_chinese_numbered_strings()?;
        GameUi::mount(&mut assets)?;
        flow.enable_hit_target(&mut assets, 0, deterministic, target_job.unwrap_or(job))?;
    }
    let mut scene = flow.scene(&mut assets, &mut font)?;
    let mut checkpoints = BTreeMap::new();
    if let Some(path) = events {
        let commands: Vec<Value> = serde_json::from_slice(&fs::read(path)?)?;
        for command in commands {
            match command["type"]
                .as_str()
                .context("action test event type missing")?
            {
                "tick" => scene.advance(
                    command["milliseconds"]
                        .as_u64()
                        .context("tick milliseconds missing")?,
                ),
                "key_state" => {
                    flow.physical_key_state(
                        command["key"].as_str().context("key missing")?,
                        command["down"].as_bool().context("key down missing")?,
                    );
                }
                "window_focus" => {
                    let focused = command["value"].as_bool().context("focus value missing")?;
                    scene.window_focus(focused);
                    flow.window_focus(focused)
                }
                "pointer" | "pointer_leave" | "mouse" | "right_mouse" if hit_test => {
                    crate::replay::execute(
                        &mut scene,
                        &mut assets,
                        &mut font,
                        &mut canvas,
                        std::slice::from_ref(&command),
                    )?;
                }
                "checkpoint" => {}
                "place" => {
                    let is_target = command["target"].as_bool().unwrap_or(false);
                    let actor = if is_target {
                        &mut flow.hit.as_mut().context("hit target not enabled")?.target
                    } else {
                        &mut flow.actor
                    };
                    let position = command["position"]
                        .as_array()
                        .context("placement position missing")?;
                    anyhow::ensure!(position.len() == 3, "placement requires three coordinates");
                    for (axis, value) in actor.runtime.physics.axes.iter_mut().zip(position) {
                        let coordinate =
                            value.as_f64().context("placement coordinate missing")? as f32;
                        anyhow::ensure!(coordinate.is_finite(), "non-finite placement");
                        axis.position = coordinate;
                    }
                    if let Some(right) = command["facing_right"].as_bool() {
                        actor.runtime.resources.facing = if right {
                            MovementDirection::Right
                        } else {
                            MovementDirection::Left
                        };
                    }
                }
                other => bail!("unknown action test event {other}"),
            }
            // 采样不能额外执行一次碰撞、收状态或消耗输入。
            if command["type"] != "checkpoint" {
                flow.update(&mut scene, &mut assets, &mut font)?;
            } else {
                let name = command["name"]
                    .as_str()
                    .context("checkpoint name missing")?;
                checkpoints.insert(name.to_owned(), flow.checkpoint(&scene));
                if let Some(path) = command["screenshot"].as_str() {
                    let target_only = command["target_only"] == true;
                    let hidden: Vec<_> = if command["actor_only"] == true || target_only {
                        scene
                            .document()
                            .controls
                            .iter()
                            .enumerate()
                            .filter(|(_, c)| {
                                if target_only {
                                    !c.name.starts_with("appearance-1-")
                                } else {
                                    c.name.starts_with("map-") || c.name.starts_with("hud:")
                                }
                            })
                            .map(|(index, _)| index)
                            .collect()
                    } else {
                        Vec::new()
                    };
                    for index in &hidden {
                        scene.set_visible(scene.id(*index)?, false)?;
                    }
                    scene.render(&mut assets, &mut font, &mut canvas)?;
                    canvas.save(&PathBuf::from(path))?;
                    for index in hidden {
                        scene.set_visible(scene.id(index)?, true)?;
                    }
                }
            }
        }
    }
    if let Some(path) = screenshot {
        scene.render(&mut assets, &mut font, &mut canvas)?;
        canvas.save(&path)?;
    } else if !inspect {
        crate::window::open_controlled(
            assets,
            font,
            scene,
            canvas,
            smoke,
            None,
            Some(Box::new(flow)),
        )?;
        return Ok(());
    }
    println!(
        "{}",
        json!({"actor":flow.checkpoint(&scene),"audio":scene.audio,"checkpoints":checkpoints,"control_names":scene.document().controls.iter().map(|c|c.name.as_str()).collect::<Vec<_>>()})
    );
    Ok(())
}

#[cfg(test)]
#[path = "action_test_visibility.rs"]
mod visibility;

#[cfg(test)]
#[path = "action_effects_test.rs"]
mod action_effects_test;

#[cfg(test)]
#[path = "invincible_benchmark.rs"]
mod invincible_benchmark;

/// 用实际 X 输入、当前攻击框和目标回调分别检查挥剑声与命中声的首个非静音采样。
#[test]
fn light_sword_audio() -> Result<()> {
    use crate::audio::{AudioProcessor, Command};
    use dnf_game::character::weapon::SwordmanWeapon;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut game = ActionTest::load(&mut assets, 0)?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, 0)?;
    game.actor
        .change_weapon(&assets.pvf, &doc, SwordmanWeapon::LightSword.index())?;
    let mut scene = game.scene(&mut assets, &mut font)?;
    let mut mixer = AudioProcessor::open(&root)?;
    for hit in [false, true] {
        if hit {
            game.enable_hit_target(&mut assets, scene.elapsed_ms() as i32, true, 0)?;
        }
        let mut events = vec![];
        game.physical_key_state("KeyX", true);
        for tick in 0..60 {
            game.update(&mut scene, &mut assets, &mut font)?;
            game.physical_key_state("KeyX", false);
            for command in scene.audio.drain() {
                let Command::Play { tag, group, .. } = &command else {
                    continue;
                };
                match tag.as_str() {
                    "R_BEAMSWDA" => assert_eq!(tick, 0),
                    "R_BEAMSWDA_HIT" => assert_eq!(
                        game.hit.as_ref().unwrap().last_hit_ms,
                        Some(scene.elapsed_ms() as i32)
                    ),
                    _ => continue,
                }
                let group = *group;
                events.push(tag.clone());
                mixer.apply(command)?;
                let mut first = [[0.; 2]];
                mixer.mix(&mut first)?;
                assert_ne!(first[0], [0.; 2]);
                mixer.stop(group);
            }
            scene.advance(16);
        }
        if hit {
            assert_eq!(events, ["R_BEAMSWDA", "R_BEAMSWDA_HIT"]);
        } else {
            assert_eq!(events, ["R_BEAMSWDA"]);
        }
    }
    Ok(())
}


/// 离屏加载完整鬼剑士动作表，按正常帧推进施放和武器变体。只在指定目录时保存抽帧。
#[test]
fn swordman_render() -> Result<()> {
    use dnf_game::character::{StateRequest, state::CharacterState};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    let mut game = ActionTest::load(&mut assets, 0)?;
    let mut c = game.appearance.character.clone();
    c.level = 60;
    c.growth = 0x11;
    let pos = game.actor.runtime.position().map(|x| x as f32);
    game.actor = PlayerCharacter::load_job(&assets.pvf, 0, pos, 0, 0, 60, c.grow_type())?;
    game.actor.runtime.network_identity = Some([0x111, 23]);
    let rows = [
        1, 3, 4, 5, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17, 20, 25, 26, 27, 28, 31, 32, 41, 50, 33, 37, 38, 39, 45,
        46, 48, 49, 58, 59, 64, 65, 67, 68, 69, 72, 73, 77, 86, 91, 94,
    ]
    .map(|id| [id, 1]);
    game.actor.install_skills(&assets.pvf, &rows)?;
    game.actor.particles.quality = 2;
    game.appearance = TestAppearance::prepare(&mut assets, &mut game.actor, c)?;
    let mut now = 0;
    let mut frames = 0;
    for (state, args) in [
        (47, vec![0]),
        (40, vec![0]),
        (35, vec![]),
        (36, vec![0]),
        (32, vec![0]),
        (24, vec![20]),
        (27, vec![0, 0]),
        (26, vec![0, 31]),
        (10, vec![0, 0, 25, 300, 500, 0, 4, 0]),
        (10, vec![0, 0, 41, 400, 550, 0, 4, 0]),
        (10, vec![0, 0, 32, 0, 600, 1, 4, 4]),
    ] {
        let capture = if state == 10 { args[2] } else { state };
        let state_code = if state == 10 {
            CharacterState::Casting
        } else {
            CharacterState::JobSpecific(state)
        };
        game.actor.receive_state(&StateRequest {
            state: state_code,
            arguments: args,
            priority: 1,
            sent: true,
        })?;
        let mut phase = 0;
        for tick in 0..1000 {
            now += 20;
            game.actor.update(now, &Default::default(), None)?;
            let change = game.actor.runtime.pending_request().is_some();
            game.actor.apply_local_notifications()?;
            game.actor.advance_particles(&assets.pvf)?;
            if tick % 5 == 0 || change {
                let mut scene = game.scene(&mut assets, &mut font)?;
                scene
                    .render(&mut assets, &mut font, &mut canvas)
                    .with_context(|| format!("state {state} tick {tick}"))?;
                if state == 47 {
                    match tick {
                        40 => assert_eq!(game.actor.effects.tails.len(), 8),
                        372 | 480 => {
                            let field = game.actor.objects.instances.iter().find(|o|
                                o.definition.index == 20051 && !o.dead).unwrap();
                            let attached = &field.attached[0];
                            let mut circle = Canvas::mobile()?;
                            for (path, clock) in [
                                (field.animation_path(), field.animation.as_ref().unwrap()),
                                (attached.path.as_str(), &attached.clock),
                            ] {
                                let mut layer = crate::animation::Player::new(assets.animation(path)?);
                                assert_eq!(layer.visual().flip, 0);
                                layer.apply_game_frame(clock)?;
                                let f = layer.visual();
                                assert_eq!(f.flip, 3);
                                let (image, index) = f.image.unwrap();
                                circle.sprite_anchored(
                                    &assets.sprite(&image, index)?, [circle.width as i32 / 2, 240], f.position,
                                    crate::canvas::SpriteStyle {
                                        scale: f.scale, rgba: f.rgba, flip: f.flip, effect: f.effect,
                                        ..Default::default()
                                    },
                                );
                            }
                            assert!(circle.pixels.iter().any(|&pixel| pixel != 0));
                            for row in circle.pixels.chunks_exact(circle.width) {
                                assert!(row.iter().eq(row.iter().rev()));
                            }
                            assert!(circle.pixels.iter().eq(circle.pixels.iter().rev()));
                            if let Some(dir) = std::env::var_os("DNF_SWORDMAN_FRAMES") {
                                circle.save(&PathBuf::from(dir).join(format!("20051-{tick}.png")))?;
                            }
                            if tick == 372 {
                                assert!(game.actor.effects.afterimages.iter().any(|trail|
                                    now - trail.start > 100 && trail.color(now).is_some()));
                            } else {
                                assert!(field.animation_path().ends_with("disappear1.ani"));
                            }
                        }
                        375 => assert!(!scene.flashes.is_empty()),
                        475 => {
                            assert_eq!(game.actor.effects.tails.len(), 7);
                            assert_eq!(game.actor.particles.particles.len(), 15);
                        }
                        _ => {}
                    }
                }
                if let Some(dir) = std::env::var_os("DNF_SWORDMAN_FRAMES")
                    && (state == 47 && matches!(tick, 40 | 95 | 120 | 165 | 375 | 450 | 455 | 460 | 465 | 470 | 475 | 480 | 485 | 490)
                        || state == 47 && change && matches!(phase, 0 | 1 | 6 | 12 | 23 | 24)
                        || state == 40 && tick == 10
                        || state == 10 && (tick == 45 || capture == 32 && tick == 0))
                {
                    canvas.save(&PathBuf::from(dir).join(format!("{capture}-{phase}-{tick}.png")))?;
                }
                frames += 1;
            }
            if change {
                phase += 1;
            }
            if game.actor.runtime.action.state == CharacterState::Standing
                && (state != 10 || tick >= 50)
            {
                break;
            }
        }
        assert_eq!(
            game.actor.runtime.action.state,
            CharacterState::Standing,
            "state {state}"
        );
        if state == 47 {
            assert_eq!(phase, 26);
        }
    }
    assert!(frames > 24);
    Ok(())
}

/// 狱血魔神通过快捷键逐次使用技能，检查两种朝向的装备动作、附层和被动对象均可绘制。
#[test]
fn berserker_render_actions() -> Result<()> {
    use dnf_game::{character::movement::MovementDirection, input::BindingInputContext};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::mobile()?;
    for facing in [MovementDirection::Right, MovementDirection::Left] {
        let mut game = ActionTest::load(&mut assets, 0)?;
        let mut c = game.appearance.character.clone();
        c.level = 60;
        c.growth = 0x13;
        let pos = game.actor.runtime.position().map(|x| x as f32);
        game.actor = PlayerCharacter::load_job(&assets.pvf, 0, pos, 0, 0, 60, c.grow_type())?;
        game.actor.runtime.network_identity = Some([0x111, 23]);
        game.actor.runtime.resources.facing = facing;
        let skills = [
            19, 23, 24, 31, 34, 40, 54, 56, 63, 66, 70, 76, 78, 79, 81, 85, 90,
        ]
        .map(|id| [id, 1]);
        game.actor.install_skills(&assets.pvf, &skills)?;
        game.actor.particles.quality = 2;
        game.appearance = TestAppearance::prepare(&mut assets, &mut game.actor, c)?;
        let mut now = 0;
        let mut device = BindingInputContext::default();
        for (skill, duration) in [
            (34, 2000),
            (23, 2000),
            (40, 2000),
            (76, 2000),
            (24, 2600),
            (79, 6800),
            (81, 4200),
            (85, 2500),
            (85, 6200),
        ] {
            let actor = &mut game.actor;
            actor.runtime.hp.value = if skill == 34 {
                1
            } else {
                actor.runtime.attributes.integer("[hp max]")?
            };
            actor
                .skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 169,
                    id: 3037,
                    additional: 5,
                    ..Default::default()
                });
            let slots = &mut actor.runtime.skill_input.entries;
            let slot = slots
                .iter()
                .position(|s| *s == Some(skill))
                .context("skill missing")?;
            slots.swap(0, slot);
            for tick in (0..duration).step_by(20) {
                let actor = &mut game.actor;
                now += 20;
                let binding = &mut actor.skill_environment.bindings;
                device.primary.set_key(binding.shortcuts[0], tick == 0);
                let held = binding.sample(&mut device, &mut actor.runtime, true);
                actor.update(now, &held, None)?;
                actor.apply_local_notifications()?;
                actor.skill_environment.inventory.take_request();
                actor.advance_particles(&assets.pvf)?;
                if tick == 0 {
                    assert_ne!(
                        actor.runtime.action.state,
                        dnf_game::character::state::CharacterState::Standing,
                        "{skill}"
                    );
                }
                if tick % 100 == 0 {
                    game.scene(&mut assets, &mut font)?
                        .render(&mut assets, &mut font, &mut canvas)
                        .with_context(|| format!("{facing:?} skill {skill} tick {tick}"))?;
                }
            }
        }
    }
    Ok(())
}
