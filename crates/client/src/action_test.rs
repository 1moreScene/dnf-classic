//! 基础动作的独立本地验证入口；直接驱动实际角色，不改变正式城镇的可用动作。
use crate::{
    appearance::AppearanceMotion, assets::Assets, canvas::Canvas, font::Font, scene::Scene,
    town::TownScene, window::Controller,
};
use anyhow::{Context, Result, bail};
use dnf_game::{
    character::{
        action_entry::ActionMotion, input::CharacterInputBindings, motion_player::BodyMotion,
        movement::MovementDirection,
    },
    input::{BindingInputContext, KEYBOARD_SCAN_CODES, keyboard_index},
    jobs::swordman::runtime::SwordmanCharacter,
};
use dnf_protocol::Character;
use dnf_pvf::{
    town::Layer,
    ui::{Control, Parameters},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::PathBuf};

pub struct ActionTest {
    pub actor: SwordmanCharacter,
    hit: Option<crate::hit_test::HitTest>,
    deterministic: bool,
    world: TownScene,
    character: Character,
    appearances: BTreeMap<BodyMotion, AppearanceMotion>,
    devices: BindingInputContext,
    bindings: CharacterInputBindings,
    reset: bool,
    close: bool,
}
impl ActionTest {
    /// 以当前 CHR 初始鬼剑士和原默认装备创建隔离验证，不读取或改写账号存档。
    pub fn load(assets: &mut Assets) -> Result<Self> {
        for manifest in [
            "character-resources.json",
            "appearance-resources.json",
            "town-resources.json",
            "town-object-resources.json",
            "town-player-resources.json",
            "character-action-resources.json",
        ] {
            assets.mount(manifest)?;
        }
        let world = TownScene::load(assets, 1, 1)?;
        let position = [
            f32::from(world.entry.position[0]),
            f32::from(world.entry.position[1]),
            0.,
        ];
        let mut actor = SwordmanCharacter::load_initial(&assets.pvf, position, 0, 0)?;
        actor.runtime.resources.motions.advance(0)?;
        let character = Character {
            slot: 0,
            name: "动作测试".into(),
            job: 0,
            growth: 0,
            level: 1,
            pvp_grade: 0,
            appearance: dnf_protocol::swordman_appearance(),
        };
        let mut appearances = BTreeMap::new();
        for (key, _) in actor.runtime.resources.motions.body_motions() {
            let tag = match key.action {
                ActionMotion::Waiting => "[waiting motion]",
                ActionMotion::Moving => "[move motion]",
                ActionMotion::Sitting => "[sit motion]",
                ActionMotion::Jump => "[jump motion]",
                ActionMotion::JumpAttack => "[jumpattack motion]",
                ActionMotion::Dash => "[dash motion]",
                ActionMotion::DashAttack => "[dashattack motion]",
                ActionMotion::NormalAttack => "[attack motion]",
                ActionMotion::Damage1 => "[damage motion 1]",
                ActionMotion::Damage2 => "[damage motion 2]",
                ActionMotion::DamageDown => "[down motion]",
                ActionMotion::Overturn => "[overturn motion]",
            };
            appearances.insert(
                key,
                AppearanceMotion::load_at(
                    assets,
                    &character,
                    tag,
                    (key.action == ActionMotion::NormalAttack).then_some(key.index),
                )?,
            );
        }
        for (&motion, appearance) in &appearances {
            let clips = appearance
                .layers
                .iter()
                .map(|path| assets.game_animation(path))
                .collect::<Result<Vec<_>>>()?;
            actor
                .runtime
                .resources
                .motions
                .install_additional_bodies(motion, clips)?;
        }
        Ok(Self {
            actor,
            hit: None,
            deterministic: false,
            world,
            character,
            appearances,
            devices: BindingInputContext::default(),
            bindings: CharacterInputBindings::fixed(),
            reset: false,
            close: false,
        })
    }
    /// 独立打击验证以角色地面宽度安排初始间距；这是测试布置，不修改任何地图出生数据。
    fn enable_hit_target(
        &mut self,
        assets: &mut Assets,
        now: i32,
        deterministic: bool,
    ) -> Result<()> {
        let mut position = self.actor.runtime.physics.axes.map(|axis| axis.position);
        position[0] += (self.actor.runtime.footprint[0] * 2) as f32;
        let mut target = SwordmanCharacter::load_initial(&assets.pvf, position, 0, now)?;
        for (&motion, appearance) in &self.appearances {
            let clips = appearance
                .layers
                .iter()
                .map(|path| assets.game_animation(path))
                .collect::<Result<Vec<_>>>()?;
            target
                .runtime
                .resources
                .motions
                .install_additional_bodies(motion, clips)?;
        }
        target.runtime.resources.facing = MovementDirection::Left;
        target.runtime.resources.motions.advance(now)?;
        let mut hit = crate::hit_test::HitTest::new(
            target,
            dnf_game::combat::damage::DamageRules::load(&assets.pvf)?,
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
        json!({"now_ms":base.resources.now_ms,"state":base.action.state.native_code(),"state_name":format!("{:?}",base.action.state),"jump_phase":base.action.jump_phase.native_code(),
            "position":base.physics.axes.map(|axis|axis.position),"velocity":base.physics.axes.map(|axis|axis.velocity),"facing":base.resources.facing,"jump_mode":base.action.jump_mode.native_code(),
            "motion":base.resources.motions.current_path(),"frame":base.resources.motions.motion_snapshot().map(|s|s.frame),"attack_index":base.action.attack_index,
            "attack_state":self.actor.attack_state.native_code(),"jump_attack_count":base.action.jump_attack_count,"mp":self.actor.usage.mp.value,
            "hp":base.hp.value,"maximum_hp":base.attributes.integer("[hp max]").expect("initialized HP attribute"),"dead":base.hp.dead,
            "z_cooling":base.skills.skills[&46].is_in_cool_time(base.resources.now_ms),"z_cool_end":base.skills.skills[&46].cool_time_end_ms,
            "super_armor":self.actor.effects.super_armor,"paused":base.hit_pause.is_some(),"target":self.hit.as_ref().map(|hit|hit.snapshot()),"effects":self.actor.effects.animations.iter().map(|effect|json!({"attached":effect.attached,"frame":effect.animation.frame})).collect::<Vec<_>>()})
    }
    /// 地图排序复用正式绘制器，两个角色与地图物件分别按地面纵坐标插入。
    fn scene(&mut self, assets: &mut Assets) -> Result<Scene> {
        let position = self.actor.runtime.position();
        self.world
            .follow([position[0].max(0) as u16, position[1].max(0) as u16]);
        let mut ys = vec![position[1]];
        if let Some(hit) = &self.hit {
            ys.push(hit.target.runtime.position()[1]);
        }
        let mut scene = self
            .world
            .scene_with_objects(assets, &ys, |scene, assets, index| {
                let mut character = self.character.clone();
                character.slot = index as u16;
                let actor = if index == 0 {
                    &self.actor
                } else {
                    &self.hit.as_ref().context("hit target missing")?.target
                };
                Self::draw_actor(
                    scene,
                    assets,
                    &self.world,
                    &character,
                    &self.appearances,
                    actor,
                )
            })?;
        scene.advance(self.actor.runtime.resources.now_ms as u64);
        Ok(scene)
    }
    /// 主体、装备、碰撞和职业特效都读取同一真实对象，不用独立绘制计时器制造受击动画。
    fn draw_actor(
        scene: &mut Scene,
        assets: &mut Assets,
        world: &TownScene,
        character: &Character,
        appearances: &BTreeMap<BodyMotion, AppearanceMotion>,
        actor: &SwordmanCharacter,
    ) -> Result<()> {
        let screen = world.screen_position(actor.runtime.position(), Layer::Normal);
        let mirrored = actor.runtime.resources.facing == MovementDirection::Left;
        let (motion, clock) = actor
            .runtime
            .resources
            .motions
            .current()
            .context("actor body missing")?;
        let appearance = appearances
            .get(&motion)
            .context("actor appearance missing")?;
        appearance.add(scene, assets, character, screen, false, false)?;
        for number in 0..appearance.layers.len() {
            let id = scene.find(&format!(
                "appearance-{}-{}-{number}",
                character.slot, character.name
            ))?;
            scene.sync_game_animation(id, clock, mirrored, 1.)?;
        }
        for (index, effect) in actor
            .effects
            .animations
            .iter()
            .enumerate()
            .filter(|(_, effect)| effect.attached)
        {
            let id = scene.add_control(
                Control::new(
                    format!("action-test-effect-{}-{index}", character.slot),
                    [
                        screen[0]
                            + if mirrored {
                                -effect.offset[0]
                            } else {
                                effect.offset[0]
                            },
                        screen[1] + effect.offset[1],
                    ],
                    Parameters::Animation {
                        path: effect.path.clone(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, &effect.animation, mirrored, effect.scale)?;
        }
        Ok(())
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
        let index = keyboard_index(key)?;
        let scan = KEYBOARD_SCAN_CODES[index as usize];
        if down {
            self.devices.primary.current_scan_codes.insert(scan);
        } else {
            self.devices.primary.current_scan_codes.remove(&scan);
        }
        Some(true)
    }
    /// 失焦清空完整按键快照，避免回到窗口后继续奔跑或攻击。
    fn window_focus(&mut self, focused: bool) {
        self.devices.primary.window_active = focused;
        if !focused {
            self.devices.primary.current_scan_codes.clear();
            self.devices.primary.previous_scan_codes.clear();
        }
    }
    /// 窗口与离屏回放共同执行物理、输入、技能使用及接收后的状态入口。
    fn update(&mut self, scene: &mut Scene, assets: &mut Assets, _font: &mut Font) -> Result<bool> {
        let now = i32::try_from(scene.elapsed_ms).context("action test clock overflow")?;
        if self.reset {
            let target_options = self.hit.as_ref().map(|_| self.deterministic);
            self.actor = SwordmanCharacter::load_initial(
                &assets.pvf,
                [
                    f32::from(self.world.entry.position[0]),
                    f32::from(self.world.entry.position[1]),
                    0.,
                ],
                0,
                now,
            )?;
            self.reset = false;
            for (&motion, appearance) in &self.appearances {
                let clips = appearance
                    .layers
                    .iter()
                    .map(|path| assets.game_animation(path))
                    .collect::<Result<Vec<_>>>()?;
                self.actor
                    .runtime
                    .resources
                    .motions
                    .install_additional_bodies(motion, clips)?;
            }
            if let Some(deterministic) = target_options {
                self.enable_hit_target(assets, now, deterministic)?;
            }
            self.devices.primary.current_scan_codes.clear();
        }
        let held = self.bindings.pressed_keys(&self.devices);
        self.actor
            .update(now, &held, Some(self.world.collision_map()))?;
        self.actor.apply_local_notifications()?;
        if let Some(hit) = &mut self.hit {
            hit.update(now, self.world.collision_map())?;
            hit.check_attack(&mut self.actor)?;
        }
        // 声音设备和落地附加对象尚未接入；本地入口逐帧清空输出，不能无限积压或伪称已播放。
        self.actor.runtime.resources.outputs.clear();
        self.devices.primary.finish_frame();
        *scene = self.scene(assets)?;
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
    let mut at = 0;
    while at < args.len() {
        match args[at].as_str() {
            "--action-test" => {}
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
    let mut font = Font::new(assets.font()?)?;
    let mut flow = ActionTest::load(&mut assets)?;
    if hit_test {
        flow.enable_hit_target(&mut assets, 0, deterministic)?;
    }
    let mut scene = flow.scene(&mut assets)?;
    let mut canvas = Canvas::new(640, 480)?;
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
                    flow.window_focus(command["value"].as_bool().context("focus value missing")?)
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
            flow.update(&mut scene, &mut assets, &mut font)?;
            if command["type"] == "checkpoint" {
                let name = command["name"]
                    .as_str()
                    .context("checkpoint name missing")?;
                checkpoints.insert(name.to_owned(), flow.snapshot());
                if let Some(path) = command["screenshot"].as_str() {
                    let hidden: Vec<_> = if command["actor_only"] == true {
                        scene
                            .document()
                            .controls
                            .iter()
                            .enumerate()
                            .filter(|(_, c)| c.name.starts_with("map-"))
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
        json!({"actor":flow.snapshot(),"checkpoints":checkpoints,"control_names":scene.document().controls.iter().map(|c|c.name.as_str()).collect::<Vec<_>>()})
    );
    Ok(())
}
