//! 通过正式摇杆、技能环和 HUD 跑女机械师。只给初始角色和场景，阶段变化全部来自职业更新。
use super::*;
use crate::{
    assets::Assets,
    game_ui::{CNRDBaseInterface, PlayerStatus},
    town::mobile,
};
use dnf_game::{
    action::{Candidate, Key, Kind},
    character::{movement::MovementDirection, state::CharacterState},
    combat::damage::DamageRules,
    jobs::{gunner::GunnerState, player::PlayerCharacter},
    passive_object::HoldTarget,
};
use dnf_protocol::{
    inventory::Item,
    peer::{SkillEffectPacket, SkillTargetPacket},
};
use dnf_pvf::ui::{Document, Parameters};
use std::path::{Path, PathBuf};

const ID: [u16; 2] = [0x111, 11];
const OTHER: [u16; 2] = [0x111, 12];
const SHORTCUTS: [i32; 6] = [79, 80, 81, 96, 28, 50];

struct Touch {
    player: PlayerCharacter,
    enemy: PlayerCharacter,
    pad: Pad,
    input: BindingInputContext,
    scene: Scene,
    now: i32,
    costs: Vec<i32>,
    charges: Vec<u16>,
    locks: Vec<[u8; 7]>,
    bombs: Vec<(SkillTargetPacket, [i32; 2])>,
}

/// 触控使用真实技能图标和计时盘，保留手机的右侧预留区。
fn scene(a: &mut Assets, reserve: i32) -> Result<Scene> {
    let mut s = Scene::from_document(
        "at-mechanic-touch",
        Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        a,
    )?;
    s.touch_controls = true;
    s.mobile_wide = true;
    s.touch_head = Some([300, 200]);
    s.hud_right_reserve = reserve;
    Ok(s)
}

/// 用实际职业 CHR 的双标识、脚点、朝向、体力生成战斗快照。
fn candidate(p: &PlayerCharacter, team: i32) -> Candidate {
    let r = &p.runtime;
    let id = r.network_identity.unwrap();
    Candidate {
        key: Key::Character(id),
        network: Some(id),
        kind: Kind::Character(5),
        team: Some(team),
        position: r.position(),
        right: r.resources.facing == MovementDirection::Right,
        level: 60,
        hp: Some(r.hp.value),
        max: Some(r.hp.value),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    }
}

impl Touch {
    /// 在真实战斗页的六个连续快捷格安装技能。一次觉醒按 0x13 拆分后的转职列初始化。
    fn new(a: &mut Assets, reserve: i32) -> Result<Self> {
        let mut p = PlayerCharacter::load_job(&a.pvf, 5, [500., 300., 0.], 1, 0, 60, 3)?;
        p.runtime.network_identity = Some(ID);
        p.runtime.resources.facing = MovementDirection::Right;
        p.install_skills(
            &a.pvf,
            &[
                [27, 5],
                [28, 1],
                [50, 1],
                [79, 10],
                [80, 5],
                [81, 7],
                [95, 3],
                [96, 1],
            ],
        )?;
        let mut enemy = PlayerCharacter::load_job(&a.pvf, 5, [650., 300., 0.], 1, 0, 60, 3)?;
        enemy.runtime.network_identity = Some(OTHER);
        enemy.runtime.controlling = false;
        // 与 ActorView::prepare 一样量取原版待机主体的首帧，两名女枪使用同一默认外观。
        let look = dnf_protocol::Character {
            slot: 0,
            name: String::new(),
            job: 5,
            growth: 0x13,
            level: 60,
            pvp_grade: 0,
            appearance: dnf_protocol::default_appearance(5)?,
        };
        let waiting = crate::appearance::AppearanceMotion::load_runtime_at(
            a,
            &look,
            "[waiting motion]",
            None,
        )?;
        let bounds = a.animation(&waiting.layers[waiting.body_layer])?.frames[0].bounds(a, 1.)?;
        enemy.runtime.install_waiting_bounds(bounds);
        p.runtime.install_waiting_bounds(bounds);
        // 场景只保留这一名静止受体，按 measure_current_body 绑定其当前动作与实测图边。
        enemy.update(0, &Default::default(), None)?;
        let motions = &mut enemy.runtime.resources.motions;
        let (motion, clock) = motions.getCurrentAnimation().expect("待机主体");
        assert_eq!(
            motion.action,
            dnf_game::character::action_entry::ActionMotion::Waiting
        );
        let frame = clock.frame.expect("待机动作帧");
        let current =
            a.animation(&waiting.layers[waiting.body_layer])?.frames[frame].bounds(a, 1.)?;
        motions.install_current_bounds(Some(current));
        p.objects
            .install_scene(ID, false, [candidate(&p, 0), candidate(&enemy, 1)].into());
        p.objects.hold_targets = [HoldTarget {
            key: Key::Character(OTHER),
            height: enemy.runtime.height,
            hittable: true,
            grabbable: true,
            grabbable_without_flag: true,
        }]
        .into();
        let slots = &mut p.runtime.skill_input.entries;
        for (i, id) in SHORTCUTS.into_iter().enumerate() {
            let from = slots.iter().position(|v| *v == Some(id)).unwrap();
            slots.swap(from, dnf_protocol::skill::QUICK_SLOTS[i].into());
        }
        p.update(0, &Default::default(), None)?;
        let mut t = Self {
            player: p,
            enemy,
            pad: Pad::default(),
            input: Default::default(),
            scene: scene(a, reserve)?,
            now: 0,
            costs: vec![],
            charges: vec![],
            locks: vec![],
            bombs: vec![],
        };
        t.pad.prepare(&t.scene, Some(Mode::Battle(5)), false, 5);
        t.sync();
        for [x, y, d] in t.pad.geo.circles {
            if d > 0 {
                assert!(
                    x - d / 2 >= -mobile::inset()
                        && x + d / 2 <= mobile::width() - mobile::inset() - reserve
                );
                assert!(y >= d / 2 && y + d / 2 <= editor::BOTTOM);
            }
        }
        for (i, id) in SHORTCUTS.into_iter().enumerate() {
            assert_eq!(t.slot(i).id, id);
        }
        Ok(t)
    }
    /// 调用与地下城 HUD 相同的可用性、MP 和蓄力刷新入口。
    fn sync(&mut self) {
        let (order, geometry) = self.pad.ring_layout();
        self.pad.rings.sync(&mut self.player, true, order, geometry);
        self.pad.sync_context(&self.scene, &mut self.player, true);
    }
    /// 读当前布局中的真实快捷格。
    fn slot(&self, i: usize) -> &ring::Slot {
        self.pad.rings.groups()[i / 4].slots[i % 4]
            .as_ref()
            .unwrap()
    }

    /// 采样真实二号设备，传递当前按键和按下沿。只采集控制席实际发出的通知。
    fn step(&mut self) -> Result<()> {
        self.now += 10;
        self.scene.elapsed_ms = self.now as u64;
        self.sync();
        let p = &mut self.player;
        let mut sample = self.pad.sample();
        sample.bind(&mut self.input, &p.skill_environment.bindings);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut self.input, &mut p.runtime, true);
        sample.apply_context(p, self.input.primary.window_active);
        p.runtime
            .set_stick(sample.stick.filter(|_| !held.is_empty()));
        p.set_aim_targets(std::iter::once(&self.enemy.runtime));
        let before = p.usage.mp.value;
        let used = p.skill_environment.consumed_mp;
        p.update(self.now, &held, None)?;
        // +78C 的扣量来自实际技能消耗统计，同一帧回蓝不影响它。改回 79 直接请求 MP。
        let cost = p.skill_environment.consumed_mp - used;
        if cost > 0 {
            self.costs.push(cost);
        } else if p.usage.mp.value < before {
            self.costs.push(before - p.usage.mp.value);
        }
        let mut out = vec![];
        p.apply_notifications(Some(&mut out))?;
        for msg in out
            .iter()
            .filter(|m| m.opcode == dnf_protocol::peer::CHANGE_SKILL_EFFECT)
        {
            if let Ok(notice) = SkillEffectPacket::<2>::decode_body(&msg.body)
                && notice.skill == 28
            {
                self.charges.push(u16::from_le_bytes(notice.data));
            }
            if let Ok(notice) = SkillEffectPacket::<7>::decode_body(&msg.body)
                && notice.skill == 96
            {
                self.locks.push(notice.data);
            }
            if let Ok(command) = SkillTargetPacket::decode_detonation(&msg.body) {
                self.bombs.push(command);
            }
        }
        p.objects.advance(self.now, p.runtime.position(), true)?;
        self.sync();
        Ok(())
    }

    /// 按固定时长推进，不用直接写入动作阶段或动画帧。
    fn steps(&mut self, n: usize) -> Result<()> {
        for _ in 0..n {
            self.step()?;
        }
        Ok(())
    }

    /// 超时时给出最后一帧的状态信息和控件快照。
    fn until(&mut self, label: &str, ready: impl Fn(&Self) -> bool) -> Result<()> {
        for _ in 0..1600 {
            if ready(self) {
                return Ok(());
            }
            self.step()?;
        }
        anyhow::bail!(
            "{label} t={} {:?} {:?} 锁定 {:?} 物件 {:?}",
            self.now,
            self.player.runtime.action.state,
            SHORTCUTS.map(|id| {
                let slot = self.slot(SHORTCUTS.iter().position(|&s| s == id).unwrap());
                (id, slot.reason, slot.remaining_ms)
            }),
            self.locks,
            self.player
                .objects
                .instances
                .iter()
                .filter(|o| !o.dead)
                .map(|o| o.definition.index)
                .collect::<Vec<_>>()
        )
    }

    /// 从圆心向四个扇区移动，指号独立于摇杆和普攻。
    fn choose(&mut self, i: usize) -> [i32; 2] {
        let [x, y, d] = self.pad.ring_layout().1[i / 4];
        let pos = [
            [x, y - d / 3],
            [x + d / 3, y],
            [x, y + d / 3],
            [x - d / 3, y],
        ][i % 4];
        assert!(self.pad.event(3, Started, Some([x, y])));
        assert!(self.pad.event(3, Moved, Some(pos)));
        assert_eq!(self.pad.rings.groups()[i / 4].selected, Some(i % 4));
        pos
    }
    /// 同帧滑动后松手，留一个无按键采样供下一次输入。
    fn tap(&mut self, i: usize) -> Result<()> {
        let pos = self.choose(i);
        assert!(self.pad.event(3, Ended, Some(pos)));
        self.steps(2)
    }
    /// 查看当前技能的真实 OBJ，排除等待回收的上一形态。
    fn objects(&self, id: u32) -> usize {
        self.player
            .objects
            .instances
            .iter()
            .filter(|o| !o.dead && o.definition.index == id)
            .count()
    }
    /// 实绘同一组技能盘和蓄力环，检查局部重画与首次绘制及安全区域。
    fn draw(
        &mut self,
        a: &mut Assets,
        font: &mut Font,
        rules: &DamageRules,
        label: &str,
    ) -> Result<()> {
        let mut s = scene(a, self.scene.hud_right_reserve)?;
        s.elapsed_ms = self.scene.elapsed_ms;
        // 复用地图投影与真实图形绘制入口，隐藏本批次后再检查其对宽屏像素的贡献。
        let mut marks = vec![];
        if self.player.g0_mark_layers().next().is_some() {
            for package in [
                "town",
                "town-object",
                "town-player",
                "town-area",
                "character-action",
            ] {
                a.mount(&format!("{package}-resources.json"))?;
            }
            let mut world = crate::town::TownScene::load(a, 1, ID[1])?;
            let [x, y, _] = self.enemy.runtime.position();
            world.follow_world([x, y]);
            for (index, layer) in self.player.g0_mark_layers().enumerate() {
                let key = format!("touch-g0-layer-{index}");
                world.draw_world_animation(&mut s, a, layer, &key)?;
                marks.push(s.find(&key)?);
            }
        }
        s.touch_counted_gauges.extend(self.player.counted_gauges());
        self.pad.reserve_status_space(&mut s);
        let mut hud = CNRDBaseInterface::default();
        let status = PlayerStatus::from_player(11, &self.player, rules);
        hud.update_gauges(self.now, status.gauges()?, None)?;
        hud.build(&mut s, a, font, &Default::default(), Some(&status), false)?;
        assert!(s.touch_counted_gauges.is_empty());
        for g in self.player.counted_gauges() {
            let frame = s.find(&format!("counted-frame-{}-0", g.slot))?;
            let [x, y] = s.states[frame.index()].position;
            let [w, h] = a.sprite("character/common/customui/frame.img", 0)?.canvas;
            assert!(s.touch_clear_of_controls([x, y, w, h]));
            let icon = s.find(&format!("counted-icon-{}", g.slot))?;
            let Parameters::Image(image) = &s.specs[icon.index()] else {
                panic!("计时盘图标缺失")
            };
            assert_eq!(image.sprite.frame, g.icon + i32::from(g.highlight_ms < 0));
        }
        s.touch_pad = self.pad.overlay()?;
        if self.pad.rings.groups()[1].locked {
            let [u, v, d] = self.pad.ring_layout().1[1];
            let pressed = (d * 13 / 10).min((v - self.pad.geo.label_top()) * 2).max(d);
            for w in [124, 250] {
                let [x, y] = s
                    .touch_pad
                    .as_ref()
                    .unwrap()
                    .skill_label([u, v, pressed], w);
                assert!(x >= self.pad.geo.left && x + w <= self.pad.geo.right);
                for [cx, cy, size] in self.pad.geo.circles {
                    assert!(
                        size == 0
                            || !hit([cx.clamp(x, x + w), cy.clamp(y, y + 30)], [cx, cy], size)
                    );
                }
            }
        }
        let canvas = || {
            if mobile::width() == 854 {
                Canvas::desktop()
            } else {
                Canvas::mobile()
            }
        };
        let mut full = canvas()?;
        assert_eq!((full.width, full.height), (mobile::width() as usize, 480));
        s.render(a, font, &mut full)?;
        let mut partial = canvas()?;
        partial.begin_frame();
        s.render_frame(a, font, &mut partial)?;
        partial.finish_frame();
        assert!(full.pixels == partial.pixels);
        if !marks.is_empty() {
            for id in marks {
                s.set_visible(id, false)?;
            }
            let mut hidden = canvas()?;
            s.render(a, font, &mut hidden)?;
            assert!(hidden.pixels != full.pixels, "锁定标记没有绘制 {label}");
        }
        if let Some(dir) = std::env::var_os("DNF_AT_MECHANIC_TOUCH").map(PathBuf::from) {
            std::fs::create_dir_all(&dir)?;
            full.save(&dir.join(format!("touch-{}-{label}.png", full.width)))?;
        }
        Ok(())
    }
}

/// 依赖真实归档、装备和计时盘，不把脚本列改成固定的手机显示值。
fn assets() -> Result<(Assets, Font, DamageRules)> {
    let mut a = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    a.touch_controls = true;
    for prefix in [
        "game-ui",
        "appearance",
        "character",
        "career",
        "gunner-mechanic",
        "at_mechanic",
        "job",
        "initial-skill",
        "common-skill",
        "skill-quickslot",
        "counted-gauge",
        "gunner-skill",
    ] {
        a.mount(&format!("{prefix}-resources.json"))?;
    }
    let font = Font::new(a.font()?)?;
    let rules = DamageRules::load(&a.pvf)?;
    Ok((a, font, rules))
}

/// 28 的取消不扣 MP。异指操作不抢占蓄力，满蓄仍等松手，早松提交主体完成帧的实际余量，冷却阻止重复点击。
#[test]
fn at_mechanic_touch_ez8() -> Result<()> {
    let (mut a, mut font, rules) = assets()?;
    for (w, h, reserve, early) in [(1920, 1080, 0, true), (2400, 1080, 68, false)] {
        mobile::configure(w, h);
        let mut t = Touch::new(&mut a, reserve)?;
        assert!(t.slot(4).charge);
        assert!(t.slot(4).reason.is_none());
        let mp = t.player.usage.mp.value;
        let cost = t.slot(4).mp;
        let limit = t.player.runtime.skills.skills[&28].static_data(0, None);
        t.choose(4);
        assert!(t.pad.event(3, Cancelled, None));
        t.steps(20)?;
        assert_eq!(t.player.usage.mp.value, mp);
        let start = t.now + 10;
        let mut prepare = 0;
        if early {
            t.tap(4)?;
            let (_, motion) = t
                .player
                .runtime
                .resources
                .motions
                .getCurrentAnimation()
                .expect("机器人动作");
            // AD8720 读取整段原时长，除以实际播放速度，按百分数换算后截断。
            prepare = (f64::from(motion.clip.duration_ms()) / f64::from(motion.speed_percent)
                * 100.) as i32;
        } else {
            let [x, y] = t.pad.geo.at(0);
            assert!(t.pad.event(1, Started, Some([x, y])));
            assert!(t.pad.event(1, Moved, Some([x - 55, y])));
            let pos = t.choose(4);
            t.until("Ez-8 起手", |t| {
                t.player.runtime.action.state.job::<GunnerState>() == Some(GunnerState::Robot)
            })?;
            assert!(t.pad.rings.groups()[1].locked);
            assert!(t.pad.event(1, Cancelled, None));
            assert!(t.pad.event(3, Moved, Some([pos[0] + 120, pos[1]])));
            t.until("Ez-8 蓄力", |t| t.pad.rings.groups()[1].progress > 0.)?;
            assert!(t.pad.rings.groups()[1].progress < 1.);
            t.draw(&mut a, &mut font, &rules, "charge")?;
            t.until("Ez-8 满蓄", |t| t.pad.rings.groups()[1].full)?;
            t.steps(15)?;
            assert!(t.charges.is_empty());
            assert_eq!(t.pad.rings.groups()[1].progress, 1.);
            t.draw(&mut a, &mut font, &rules, "full")?;
            assert!(t.pad.event(3, Ended, Some(pos)));
        }
        t.until("释放", |t| !t.charges.is_empty())?;
        // 例：375 毫秒的主体按 10 毫秒采样，首个结束帧已有 5 毫秒余量。
        let expected = if early {
            let residual = t.now - start - prepare;
            assert!((0..10).contains(&residual));
            residual
        } else {
            limit
        };
        assert_eq!(t.charges, [expected as u16]);
        assert_eq!(t.costs, [cost]);
        assert_eq!(t.slot(4).reason, Some("cooldown"));
        t.tap(4)?;
        assert_eq!(t.charges.len(), 1);
        assert_eq!(t.costs, [cost]);
        t.draw(&mut a, &mut font, &rules, "cooldown")?;
    }
    Ok(())
}

/// 从第一环开始 G-1，同形态连按，依次改装 G-2、G-3 和 G-1。双指移动锁定座标，跳跃提前结束瞄准。
#[test]
fn at_mechanic_touch_transform() -> Result<()> {
    let (mut a, mut font, rules) = assets()?;
    mobile::configure(2868, 1320);
    let mut t = Touch::new(&mut a, 36)?;
    assert_eq!(t.slot(0).reason, None);
    for i in 1..=3 {
        assert_eq!(t.slot(i).reason, Some("state"));
    }
    let initial = t.player.usage.mp.value;
    t.tap(3)?;
    assert_eq!(initial, t.player.usage.mp.value);
    assert_eq!(t.slot(3).remaining_ms, 0);
    t.tap(0)?;
    t.until("G-1 组装", |t| {
        t.objects(22247) == 1 && t.slot(0).reason.is_none() && t.slot(1).reason.is_none()
    })?;
    assert_eq!(t.slot(3).reason, Some("materials"));
    t.player.skill_environment.inventory.observe(&Item {
        slot: 169,
        id: 3037,
        additional: 5,
        ..Default::default()
    });
    t.sync();
    assert_eq!(t.slot(3).reason, None);
    let repeat = t.costs.clone();
    for _ in 0..4 {
        t.tap(0)?;
        assert_eq!(t.slot(0).mp, 0);
        assert_eq!(t.costs, repeat);
        assert_eq!(t.objects(22247), 1);
    }
    t.draw(&mut a, &mut font, &rules, "g1")?;
    for (index, manager, child, n) in [
        (1, 22249, 22250, 3),
        (2, 22251, 22252, 6),
        (0, 22247, 22248, 0),
    ] {
        t.until("允许改装", |t| t.slot(index).reason.is_none())?;
        let cost = t.slot(index).mp;
        assert!(cost > 0);
        let before = t.costs.len();
        t.tap(index)?;
        assert_eq!(&t.costs[before..], &[cost]);
        t.until("改装结束", |t| {
            t.objects(manager) == 1 && t.player.runtime.action.state == CharacterState::Standing
        })?;
        if n > 0 {
            assert_eq!(t.objects(child), n);
        }
        assert_eq!(t.player.counted_gauges().count(), 1);
        t.draw(&mut a, &mut font, &rules, ["g1-return", "g2", "g3"][index])?;
    }
    t.until("G-0 就绪", |t| t.slot(3).reason.is_none())?;
    t.tap(3)?;
    assert_eq!(
        t.player.runtime.action.state.job::<GunnerState>(),
        Some(GunnerState::G0)
    );
    t.until("G-0 光标", |t| {
        t.player
            .objects
            .effects
            .iter()
            .any(|e| e.path.ends_with("lockoncursor1.ani"))
    })?;
    let origin = t.player.camera_position();
    let body = t.player.runtime.position();
    let [x, y] = t.pad.geo.at(0);
    assert!(t.pad.event(1, Started, Some([x, y])));
    assert!(t.pad.event(2, Started, Some(t.pad.geo.at(1))));
    t.until("G-0 锁定", |t| !t.locks.is_empty())?;
    assert_eq!(t.locks[0][..4], [12, 0, 17, 1]);
    let s = &t.player.runtime.skills.skills[&96].data.static_data;
    assert_eq!(t.locks[0][4..], [1, s[1].min(s[3]) as u8, s[3] as u8]);
    assert!(t.pad.event(1, Moved, Some([x + 60, y])));
    t.steps(12)?;
    assert!(t.player.camera_position()[0] > origin[0]);
    assert_eq!(t.player.runtime.position(), body);
    assert!(t.player.g0_mark_layers().count() >= 3);
    t.draw(&mut a, &mut font, &rules, "g0-lock")?;
    assert!(t.pad.event(1, Cancelled, None));
    assert!(t.pad.event(2, Cancelled, None));
    // 人型护甲用 S3，每一组出现动画都按当前 gunner.sd 的间隔启动。
    t.until("G-0 角色满锁定", |t| {
        t.player
            .g0_mark_layers()
            .any(|layer| layer.path.ends_with("lockonmarkfull1.ani"))
    })?;
    t.draw(&mut a, &mut font, &rules, "g0-full")?;
    let jump = t.pad.geo.at(2);
    assert!(t.pad.event(4, Started, Some(jump)));
    assert!(t.pad.event(4, Ended, Some(jump)));
    t.steps(35)?;
    assert_eq!(t.objects(22269), 1);
    assert_eq!(t.locks.len(), 1);
    assert_eq!(t.slot(3).reason, Some("cooldown"));
    assert!(t.slot(3).remaining_ms > 0);
    t.draw(&mut a, &mut font, &rules, "g0-release")?;
    Ok(())
}

/// 50 使用第二环右滑。未确认触碰不发指令，短按不带坐标，按住后用另一指移动并松开或等待 S4。
#[test]
fn at_mechanic_touch_detonation() -> Result<()> {
    let (mut a, mut font, rules) = assets()?;
    mobile::configure(2400, 1080);
    for mode in 0..3 {
        let mut t = Touch::new(&mut a, 68)?;
        let me = candidate(&t.player, 0);
        let id = [0x211, 3];
        let robot = Candidate {
            network: Some(id),
            key: Key::Monster(id),
            kind: Kind::Monster(60003),
            position: [530, 300, 0],
            master: Some(me.key),
            ..me
        };
        let enemy = Candidate {
            network: Some([0x211, 4]),
            key: Key::Monster([0x211, 4]),
            team: Some(1),
            ..robot
        };
        t.player
            .objects
            .install_scene(ID, false, [me, robot, enemy].into());
        assert!(t.slot(5).charge);
        let cost = t.slot(5).mp;
        let before = t.player.usage.mp.value;
        t.choose(5);
        assert!(t.pad.event(3, Cancelled, None));
        t.steps(20)?;
        assert!(t.bombs.is_empty());
        assert_eq!(t.player.usage.mp.value, before);
        if mode == 0 {
            t.tap(5)?;
        } else {
            let point = t.choose(5);
            t.until("引爆准星", |t| {
                t.player.runtime.cursor_effects().next().is_some()
            })?;
            assert!(t.pad.rings.groups()[1].locked);
            let start = t.player.runtime.cursor_effects().next().unwrap().position;
            assert_eq!(
                t.player.runtime.cursor_position(),
                Some([start[0], start[1]])
            );
            let [x, y] = t.pad.geo.at(0);
            assert!(t.pad.event(1, Started, Some([x, y])));
            assert!(t.pad.event(1, Moved, Some([x + 60, y])));
            t.steps(10)?;
            assert!(t.player.runtime.cursor_effects().next().unwrap().position[0] > start[0]);
            assert!(t.pad.event(1, Cancelled, None));
            t.steps(2)?;
            assert!(t.bombs.is_empty());
            if mode == 1 {
                t.draw(&mut a, &mut font, &rules, "detonate")?;
                assert!(t.pad.event(3, Ended, Some(point)));
            }
        }
        t.until("引爆指令", |t| !t.bombs.is_empty())?;
        assert_eq!(t.bombs.len(), 1);
        assert!(t.player.runtime.cursor_position().is_none());
        let (list, point) = &t.bombs[0];
        assert_eq!(list.identity, ID);
        assert_eq!(list.targets, [id]);
        if mode == 0 {
            assert_eq!(*point, [0xffff; 2]);
        } else {
            assert!(point[0] > me.position[0] && point[0] < 0xffff);
            assert_eq!(point[1], me.position[1]);
        }
        assert_eq!(t.costs, [cost]);
        t.steps(3)?;
        assert!(!t.pad.rings.groups()[1].locked);
        assert_eq!(t.slot(5).reason, Some("cooldown"));
    }
    Ok(())
}
