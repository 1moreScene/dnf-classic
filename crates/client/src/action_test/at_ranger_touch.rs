//! 女漫游的手势走正式触控、快捷栏和角色输入。只有预置职业、装备栏、背包和出生位置，不写入动作。
use super::*;
use crate::{
    touch_pad::{Mode, Pad, ring},
    window::TouchPhase::{Cancelled, Ended, Moved, Started},
};
use dnf_game::{
    character::state::{CharacterState as State, JumpPhase},
    jobs::gunner::GunnerState as G,
};
use dnf_protocol::skill::QUICK_SLOTS;
use std::collections::BTreeSet;

const STICK: u64 = 3;
const BUTTON: u64 = 4;
const RING: u64 = 9;
const ABILITIES: [i32; 6] = [100, 3, 6, 7, 15, 51];

struct Touch {
    pad: Pad,
    device: BindingInputContext,
    game: ActionTest,
    ui: GameUi,
    rules: dnf_game::combat::damage::DamageRules,
    now: i32,
    history: Vec<(G, Vec<i32>)>,
    objects: BTreeSet<u32>,
    inventory: Vec<u32>,
    stock: dnf_protocol::inventory::Item,
    canvas: Canvas,
}

impl Touch {
    /// 觉醒位保留在角色资料，职业索引仍使用女枪与漫游。由正式快捷槽查找已学技能。
    fn load(assets: &mut Assets, right: bool) -> Result<Self> {
        Self::with_view(assets, right, false)
    }

    /// 2868×1320 全屏按手机视口换算，在装图前确定当前宽度。
    fn with_view(assets: &mut Assets, right: bool, phone: bool) -> Result<Self> {
        let mut canvas = if phone {
            assert_eq!(crate::town::mobile::configure(2868, 1320), 1043);
            Canvas::mobile()?
        } else {
            Canvas::desktop()?
        };
        assert_eq!(
            (canvas.width, canvas.height),
            (if phone { 1043 } else { 854 }, 480)
        );
        let mut learned = ABILITIES.map(|s| [s as u8, 1]).to_vec();
        learned.extend([[18, 1], [94, 1]]);
        let mut game = at_ranger_sonic::setup(assets, 5, 1, 0, right, &learned)?;
        // 测试装备和伤害资料共用枪手回放，角色外观保存觉醒位。
        game.appearance.character.growth = 0x11;
        let player = &mut game.actor;
        let slots = &mut player.runtime.skill_input.entries;
        for (n, id) in ABILITIES.into_iter().enumerate() {
            let source = slots
                .iter()
                .position(|s| *s == Some(id))
                .context("missing skill slot")?;
            slots.swap(source, usize::from(QUICK_SLOTS[n]));
        }
        let stock = dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 100,
            ..Default::default()
        };
        player.skill_environment.inventory.observe(&stock);
        let scene = game.map_scene(assets)?;
        let mut pad = Pad::default();
        pad.prepare(&scene, Some(Mode::Battle(5)), false, 5);
        canvas.mask_mobile_edges(scene.mobile_wide);
        let mut b = Self {
            pad,
            device: Default::default(),
            ui: game.local_ui()?,
            rules: dnf_game::combat::damage::DamageRules::load(&assets.pvf)?,
            game,
            now: 0,
            history: Vec::new(),
            objects: BTreeSet::new(),
            inventory: Vec::new(),
            stock,
            canvas,
        };
        b.step(assets)?;
        Ok(b)
    }

    /// 手机触点以全屏坐标回放，验证视口反投影后仍命中原界面位置。
    fn event(
        &mut self,
        id: u64,
        phase: crate::window::TouchPhase,
        point: Option<[i32; 2]>,
    ) -> bool {
        let p = point.map(|xy| {
            let c = &self.canvas;
            let [w, h] = if c.width == 1043 {
                [2868, 1320]
            } else {
                [c.width, c.height]
            };
            let x = (f64::from(xy[0] + c.ime_origin_x()) + 0.5) * w as f64 / c.width as f64;
            let y = (f64::from(xy[1]) + 0.5) * h as f64 / c.height as f64;
            let actual = c.pointer(x, y, w, h).expect("outside viewport");
            assert_eq!(actual, xy);
            actual
        });
        self.pad.event(id, phase, p)
    }

    /// 只从真实技能环读取键位和几何信息，独立键和方向槽共用角色快捷栏状态。
    fn locate(&self, id: i32) -> (&ring::Group, usize, &ring::Slot) {
        self.pad
            .rings
            .groups()
            .iter()
            .find_map(|g| {
                g.slots
                    .iter()
                    .enumerate()
                    .find_map(|(d, s)| s.as_ref().filter(|s| s.id == id).map(|s| (g, d, s)))
            })
            .unwrap_or_else(|| panic!("missing touch skill {id}"))
    }

    /// 拖到本技能的对应方向。按住时不发送松手，由正式长按判定进入蓄力。
    fn cast(&mut self, id: i32, hold: bool) -> [i32; 2] {
        let (g, d, s) = self.locate(id);
        assert_eq!(
            s.reason, None,
            "skill {id} t={} state={:?}",
            self.now, self.game.actor.runtime.action.state
        );
        let [x, y, size] = g.geometry;
        let [dx, dy] = [[0, -1], [1, 0], [0, 1], [-1, 0]][d];
        let point = [x + dx * size / 3, y + dy * size / 3];
        assert!(self.event(RING, Started, Some([x, y])));
        assert!(self.event(RING, Moved, Some(point)));
        if !hold {
            assert!(self.event(RING, Ended, Some(point)));
        }
        point
    }

    /// 普攻、跳跃和 Z 键在布局换算后的真实中心轻点。
    fn tap(&mut self, assets: &Assets, name: &str) -> Result<()> {
        let point = serde_json::from_value(self.pad.inspect().unwrap()[name].clone())?;
        assert!(self.event(BUTTON, Started, Some(point)));
        assert!(self.event(BUTTON, Ended, Some(point)));
        self.step(assets)
    }

    /// 背包请求只统计控制端实际提交次数，模拟服务端同步完成，不手动改写技能消耗。
    fn step(&mut self, assets: &Assets) -> Result<()> {
        self.now += 10;
        let p = &mut self.game.actor;
        // 按副本更新顺序，采样上帧的镜头及本机玩家视角，再接收当帧动作。
        let frame = self.game.world.particle_frame(assets, self.now as u64);
        p.particles.configure(
            dnf_game::particle_quality::EffectFrame {
                local_owner: true,
                ..frame
            },
            &assets.particle_random,
        );
        p.runtime.damage.random = assets.particle_random.state.clone();
        p.skill_camera_origin(self.game.world.camera);
        let (order, geo) = self.pad.ring_layout();
        self.pad.rings.sync(p, true, order, geo);
        let mut input = self.pad.sample();
        input.bind(&mut self.device, &p.skill_environment.bindings);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut self.device, &mut p.runtime, true);
        input.apply_context(p, self.device.primary.window_active);
        p.runtime
            .set_stick(input.stick.filter(|_| !held.is_empty()));
        p.update(self.now, &held, Some(self.game.world.collision_map()))?;
        if let Some(q) = p.runtime.pending_request()
            && let Some(g) = q.state.job::<G>()
        {
            self.history.push((g, q.arguments.clone()));
        }
        p.apply_local_notifications()?;
        p.advance_particles(&assets.pvf)?;
        let [x, y, _] = p.camera_position();
        self.game.world.follow_world([x, y]);
        if let Some(zoom) = p.effects.zoom_frame(self.now) {
            self.game.world.apply_zoom(zoom, p.runtime.position());
        }
        if let Some(items) = p.skill_environment.inventory.take_request() {
            for i in items {
                assert_eq!((self.stock.slot, self.stock.id), (i.slot, i.id));
                self.stock.additional = self
                    .stock
                    .additional
                    .checked_sub(i.amount)
                    .context("insufficient materials")?;
                self.inventory.push(i.id);
            }
            // 背包通知先清除旧快照，再装入本次真实消费后的剩余堆叠。
            p.skill_environment.inventory.refresh(false);
            p.skill_environment.inventory.observe(&self.stock);
        }
        self.objects
            .extend(p.objects.instances.iter().map(|o| o.definition.index));
        self.pad.rings.sync(p, true, order, geo);
        Ok(())
    }

    /// 各阶段由角色动作时钟结束。上限只用于检测动作未正常恢复。
    fn wait(&mut self, assets: &Assets, ready: impl Fn(&PlayerCharacter) -> bool) -> Result<()> {
        let start = self.now;
        while !ready(&self.game.actor) {
            assert!(
                self.now - start < 12000,
                "stuck {:?}, requests {:?}",
                self.game.actor.runtime.action.state,
                self.history
            );
            self.step(assets)?;
        }
        Ok(())
    }

    /// 真实移动端叠层、快捷槽、场景精灵和角色统一绘制，按整帧对照保留画布。
    fn draw(&mut self, assets: &mut Assets, font: &mut Font, tag: &str) -> Result<()> {
        let mut scene = self.game.map_scene_at_camera(assets)?;
        scene.camera_zoom = self
            .game
            .world
            .camera_zoom
            .map(|zoom| (scene.states.len(), zoom));
        // 正式 HUD 设置触控层的绘制位置及血条、物品栏，镜头只作用于地图。
        let character = &self.game.appearance.character;
        let status = PlayerStatus::from_player(character.slot, &self.game.actor, &self.rules);
        self.ui
            .hud
            .update_gauges(self.now, status.gauges()?, None)?;
        self.ui
            .build(&mut scene, assets, font, character, Some(&status))?;
        scene.update_skill_slots(&mut self.game.actor)?;
        self.pad.prepare(&scene, Some(Mode::Battle(5)), false, 5);
        self.pad.sync_context(&scene, &mut self.game.actor, true);
        scene.touch_pad = self.pad.overlay()?;
        // 手机战斗中快捷栏只在设置页打开。单独读取设置页图标，与本帧技能环逐个比较。
        let mut slots = Scene::from_document(
            "at_ranger_touch",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            assets,
        )?;
        slots.mobile_wide = scene.mobile_wide;
        slots.build_skill_slots(assets, true)?;
        slots.update_skill_slots(&mut self.game.actor)?;
        for id in ABILITIES {
            let s = self.locate(id).2;
            let hud = slots
                .skill_slots
                .values()
                .find(|k| k.slot == QUICK_SLOTS[usize::from(s.index)])
                .unwrap();
            let icon = &serde_json::to_value(hud)?["icon"];
            assert_eq!(icon["id"], id);
            assert_eq!(
                !icon["disabled"].is_null(),
                s.reason.is_some(),
                "{id} {tag}"
            );
            assert_eq!(
                icon["remaining_ms"].as_i64().unwrap().max(0),
                i64::from(s.remaining_ms)
            );
        }
        self.canvas.begin_frame();
        scene.render_frame(assets, font, &mut self.canvas)?;
        self.canvas.finish_frame();
        let frame = if self.canvas.width == 1043 {
            Canvas::mobile
        } else {
            Canvas::desktop
        };
        let mut full = frame()?;
        scene.render(assets, font, &mut full)?;
        assert!(self.canvas.pixels == full.pixels, "retained frame {tag}");
        if let Some(dir) = std::env::var_os("DNF_AT_RANGER_TOUCH_FRAMES").map(PathBuf::from) {
            fs::create_dir_all(&dir)?;
            full.save(&dir.join(format!("{tag}.png")))?;
        }
        scene.touch_pad = None;
        let mut control = frame()?;
        scene.render(assets, font, &mut control)?;
        assert!(control.pixels != full.pixels, "missing overlay {tag}");
        Ok(())
    }
}

/// 触控与桌面共享的战斗资源。原场景和快捷栏另需西海岸地图、选项键帽及 HUD。
fn load_assets() -> Result<Assets> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.touch_controls = true;
    GameUi::mount(&mut assets)?;
    for name in ["dungeon-noirpera-apc", "town-area", "at_ranger"] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    Ok(assets)
}

/// 真实触点进入双枪、跳射、枪刃、蓄力回旋、回旋枪和终结。恢复后检查冷却、快捷栏和脱离变身。
#[test]
fn at_ranger_touch_twin() -> Result<()> {
    let mut assets = load_assets()?;
    let mut font = Font::new(assets.font()?)?;
    for right in [false, true] {
        let mut b = Touch::load(&mut assets, right)?;
        let stand = |p: &PlayerCharacter| p.runtime.action.state == State::Standing;
        b.draw(&mut assets, &mut font, &format!("{right}-idle"))?;
        b.cast(100, false);
        b.step(&assets)?;
        assert_eq!(
            b.game.actor.runtime.action.state.job::<G>(),
            Some(G::TwinStart)
        );
        assert!(
            b.game
                .actor
                .runtime
                .common_skills
                .timed_statuses(b.now)
                .any(|(id, _, _)| id == 100)
        );
        b.draw(&mut assets, &mut font, &format!("{right}-start"))?;
        b.wait(&assets, stand)?;
        assert_eq!(b.locate(100).2.reason, None);
        assert_eq!(b.locate(100).2.mp, 0);
        assert_eq!(b.locate(15).2.reason, Some("state"));
        assert!(b.locate(3).2.charge);
        assert_eq!(b.inventory, [3037]);
        b.tap(&assets, "jump")?;
        b.wait(&assets, |p| {
            p.runtime.action.state == State::Jump
                && p.runtime.action.jump_phase == JumpPhase::Airborne
        })?;
        b.tap(&assets, "attack")?;
        assert_eq!(
            b.game.actor.runtime.action.state.job::<G>(),
            Some(G::TwinJumpGun)
        );
        assert!(b.objects.contains(&22277));
        b.draw(&mut assets, &mut font, &format!("{right}-air"))?;
        b.wait(&assets, stand)?;
        b.tap(&assets, "skill")?;
        assert_eq!(
            b.game.actor.runtime.action.state.job::<G>(),
            Some(G::TwinKnife)
        );
        b.wait(&assets, stand)?;
        b.cast(7, false);
        b.step(&assets)?;
        assert_eq!(
            b.game.actor.runtime.action.state.job::<G>(),
            Some(G::TwinHawk)
        );
        b.wait(&assets, stand)?;
        assert!(b.objects.contains(&22273) && b.objects.contains(&22274));
        let point = b.cast(3, true);
        b.wait(&assets, |p| {
            p.runtime.action.state.job::<G>() == Some(G::TwinSomersault)
        })?;
        b.draw(&mut assets, &mut font, &format!("{right}-hold"))?;
        if !right {
            assert!(b.event(RING, Ended, Some(point)));
        }
        b.wait(&assets, stand)?;
        assert!(
            b.history
                .iter()
                .any(|(g, args)| *g == G::TwinSomersault && args == &[1, i32::from(right)]),
            "{:?}",
            b.history
        );
        b.tap(&assets, "attack")?;
        assert_eq!(
            b.game.actor.runtime.action.state.job::<G>(),
            Some(G::TwinGun)
        );
        b.draw(&mut assets, &mut font, &format!("{right}-gun"))?;
        b.cast(100, false);
        b.step(&assets)?;
        assert_eq!(
            b.game.actor.runtime.action.state.job::<G>(),
            Some(G::TwinFinish)
        );
        b.draw(&mut assets, &mut font, &format!("{right}-finish"))?;
        b.wait(&assets, |p| {
            p.runtime.action.state.job::<G>() == Some(G::TwinFinish)
                && p.runtime.action.first_state_argument == Some(1)
        })?;
        b.draw(&mut assets, &mut font, &format!("{right}-rapid"))?;
        b.wait(&assets, |p| {
            p.effects.zoom_frame(p.runtime.resources.now_ms).is_some()
        })?;
        let fx = b
            .game
            .actor
            .objects
            .effects
            .iter()
            .find(|fx| fx.path.ends_with("/finishfinaleffect.ani"))
            .context("missing finish effect")?;
        assert_eq!(fx.animation.flip_type, Some(3));
        assert_eq!(fx.map_layer(), dnf_pvf::town::Layer::Cover);
        // 缩放转入回程前截取终结闪光，结束后镜头须恢复。
        for _ in 0..10 {
            b.step(&assets)?;
        }
        assert!(b.game.world.camera_zoom.is_some());
        b.draw(&mut assets, &mut font, &format!("{right}-burst"))?;
        b.wait(&assets, stand)?;
        b.wait(&assets, |p| {
            p.effects.zoom_frame(p.runtime.resources.now_ms).is_none()
                && p.objects.effects.is_empty()
                && p.effects.visible_flashes(|_| true).next().is_none()
        })?;
        assert!(b.game.world.camera_zoom.is_none());
        b.step(&assets)?;
        assert!(
            !b.game
                .actor
                .runtime
                .common_skills
                .timed_statuses(b.now)
                .any(|(id, _, _)| id == 100)
        );
        assert_eq!(b.inventory, [3037]);
        assert_eq!(b.locate(100).2.reason, Some("cooldown"));
        assert_eq!(b.locate(15).2.reason, None);
        assert!(!b.locate(3).2.charge);
        b.draw(&mut assets, &mut font, &format!("{right}-restored"))?;
    }
    Ok(())
}

/// 移动射击走 X 延迟发射、Z 转身和两种退出。双鹰回旋仅在实际接枪窗口允许再次投出。
#[test]
fn at_ranger_touch_shared() -> Result<()> {
    let mut assets = load_assets()?;
    let mut font = Font::new(assets.font()?)?;
    for (right, phone) in [(false, false), (true, false), (true, true)] {
        let mut b = Touch::with_view(&mut assets, right, phone)?;
        // 取消选中的触点不得提交技能或截走下一次按下。
        b.cast(15, true);
        assert!(b.event(RING, Cancelled, None));
        b.step(&assets)?;
        assert_eq!(b.game.actor.runtime.action.state, State::Standing);
        b.cast(15, false);
        b.step(&assets)?;
        assert_eq!(
            b.game.actor.runtime.action.state.job::<G>(),
            Some(G::WalkShoot)
        );
        b.step(&assets)?;
        let old = b.game.actor.runtime.resources.facing;
        b.tap(&assets, "skill")?;
        assert_eq!(b.game.actor.runtime.resources.facing, old.opposite());
        // 一指持续拨动摇杆，另一指点射。只取消第二指时仍须保留移动。
        let [x, y]: [i32; 2] = serde_json::from_value(b.pad.inspect().unwrap()["center"].clone())?;
        let dir = if right { -1 } else { 1 };
        let start = b.game.actor.runtime.position()[0];
        assert!(b.event(STICK, Started, Some([x, y])));
        assert!(b.event(STICK, Moved, Some([x + dir * 40, y])));
        let fire = serde_json::from_value(b.pad.inspect().unwrap()["attack"].clone())?;
        assert!(b.event(BUTTON, Started, Some(fire)));
        assert!(b.event(BUTTON, Cancelled, None));
        b.step(&assets)?;
        assert_ne!(b.pad.inspect().unwrap()["mode"], "idle");
        assert!(b.game.actor.objects.instances.is_empty());
        b.tap(&assets, "attack")?;
        b.wait(&assets, |p| !p.objects.instances.is_empty())?;
        assert!((b.game.actor.runtime.position()[0] - start) * dir > 0);
        assert_eq!(
            b.game.actor.runtime.action.state.job::<G>(),
            Some(G::WalkShoot)
        );
        assert_eq!(b.locate(15).2.mp, 0);
        let tag = if phone {
            "phone"
        } else if right {
            "true"
        } else {
            "false"
        };
        b.draw(&mut assets, &mut font, &format!("{tag}-walk-fire"))?;
        assert!(b.event(
            STICK,
            if right { Ended } else { Cancelled },
            Some([x + dir * 40, y])
        ));
        b.step(&assets)?;
        assert_eq!(b.pad.inspect().unwrap()["mode"], "idle");
        b.step(&assets)?;
        let stopped = b.game.actor.runtime.position()[0];
        for _ in 0..5 {
            b.step(&assets)?;
        }
        assert_eq!(b.game.actor.runtime.position()[0], stopped);
        b.draw(&mut assets, &mut font, &format!("{tag}-walk-release"))?;
        if right {
            b.tap(&assets, "jump")?;
        } else {
            b.cast(15, false);
            b.step(&assets)?;
        }
        assert_eq!(b.game.actor.runtime.action.state, State::Standing);
        assert_eq!(b.locate(15).2.reason, Some("cooldown"));
        b.step(&assets)?;
        if phone {
            b.draw(&mut assets, &mut font, "phone-walk-restored")?;
            continue;
        }
        let count = b.inventory.len();
        b.cast(51, false);
        b.step(&assets)?;
        assert_eq!(
            b.game.actor.runtime.action.state.job::<G>(),
            Some(G::DoubleGunhawk)
        );
        assert!(b.locate(51).2.reason.is_some());
        let mut repeats = 0;
        for _ in 0..1200 {
            if b.game.actor.runtime.action.state.job::<G>() == Some(G::DoubleGunhawk)
                && b.locate(51).2.reason.is_none()
            {
                assert_eq!(b.locate(51).2.mp, 0);
                b.cast(51, false);
                repeats += 1;
            }
            b.step(&assets)?;
            if b.objects.contains(&22254)
                && b.game.actor.runtime.action.state == State::Standing
                && !b
                    .game
                    .actor
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 22254)
            {
                break;
            }
        }
        assert_eq!(b.inventory.len(), count + 1);
        assert!(b.objects.contains(&22254));
        assert_eq!(repeats, 2, "{:?}", b.history);
        assert_eq!(b.game.actor.runtime.action.state, State::Standing);
        assert!(
            !b.game
                .actor
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 22254)
        );
    }
    Ok(())
}

/// 触控普攻接刺踢，原本被动技能不绑定额外按键。
#[test]
fn at_ranger_touch_cut() -> Result<()> {
    let mut assets = load_assets()?;
    let mut font = Font::new(assets.font()?)?;
    for right in [false, true] {
        let mut b = Touch::load(&mut assets, right)?;
        b.tap(&assets, "attack")?;
        b.step(&assets)?;
        assert_eq!(b.game.actor.runtime.action.state, State::NormalAttack);
        b.cast(7, false);
        b.step(&assets)?;
        assert_eq!(
            b.game.actor.runtime.action.state.job::<G>(),
            Some(G::FastKnee)
        );
        assert!(b.objects.contains(&22265));
        b.draw(&mut assets, &mut font, &format!("{right}-cut"))?;
        b.wait(&assets, |p| {
            p.runtime.action.state == State::Standing && p.objects.instances.is_empty()
        })?;
        b.draw(&mut assets, &mut font, &format!("{right}-cut-end"))?;
    }
    Ok(())
}
