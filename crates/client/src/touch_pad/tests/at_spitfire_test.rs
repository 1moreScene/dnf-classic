//! 女枪手雷的触控、库存和余次显示共用本地通知及角色时钟。
use super::*;
use crate::{
    assets::Assets,
    game_ui::{CNRDBaseInterface, PlayerStatus},
    town::mobile,
};
use dnf_game::{
    character::state::{CharacterState, JumpPhase},
    combat::damage::DamageRules,
    jobs::{gunner::GunnerState, player::PlayerCharacter},
};
use dnf_pvf::ui::{Document, Parameters};
use std::path::{Path, PathBuf};

struct Battle {
    player: PlayerCharacter,
    pad: Pad,
    devices: BindingInputContext,
    scene: Scene,
    now: i32,
}

/// 按实际视口和右侧面板预留区投影触点，HUD 拿到的也是同一个可用宽度。
fn viewport(assets: &mut Assets, reserve: i32) -> Result<Scene> {
    let mut scene = Scene::from_document(
        "at-spitfire-touch",
        Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        assets,
    )?;
    scene.mobile_wide = true;
    scene.touch_controls = true;
    scene.touch_head = Some([300, 200]);
    scene.hud_right_reserve = reserve;
    Ok(scene)
}

impl Battle {
    /// 加载技能和绑定，不直接写动作、库存、CD 或跳跃参数。
    fn new(assets: &mut Assets, job: u8, reserve: i32) -> Result<Self> {
        let mut p = PlayerCharacter::load_job(&assets.pvf, job, [300., 300., 0.], 0, 0, 60, 4)?;
        p.runtime.network_identity = Some([0x111, 11]);
        p.install_skills(&assets.pvf, &[[56, 5], [57, 1], [58, 1], [77, 1], [82, 1]])?;
        p.objects.install_scene([0x111, 11], false, [].into());
        let slots = &mut p.runtime.skill_input.entries;
        for (i, id) in [56, 57, 58, 77].into_iter().enumerate() {
            let from = slots.iter().position(|s| *s == Some(id)).unwrap();
            slots.swap(from, dnf_protocol::skill::QUICK_SLOTS[i] as usize);
        }
        p.update(0, &Default::default(), None)?;
        let mut battle = Self {
            player: p,
            pad: Pad::default(),
            devices: Default::default(),
            scene: viewport(assets, reserve)?,
            now: 0,
        };
        battle.pad.enabled = true;
        battle
            .pad
            .prepare(&battle.scene, Some(Mode::Battle(job)), false, job);
        battle.sync();
        for [x, y, d] in battle.pad.geo.circles {
            if d > 0 {
                assert!(
                    x - d / 2 >= -mobile::inset()
                        && x + d / 2 <= mobile::width() - mobile::inset() - reserve
                );
                assert!(y - d / 2 >= 0 && y + d / 2 <= editor::BOTTOM);
            }
        }
        Ok(battle)
    }

    /// 从同一人物更新快捷环和跳跃键上的空中提示。
    fn sync(&mut self) {
        let (order, geometry) = self.pad.ring_layout();
        self.pad.rings.sync(&mut self.player, true, order, geometry);
        self.pad.sync_context(&self.scene, &mut self.player, true);
    }

    /// 依照 dungeon.rs 依次采样设备、应用上下文、设置摇杆，然后走控制端请求和本地接收。
    fn step(&mut self) -> Result<()> {
        self.now += 10;
        self.scene.elapsed_ms = self.now as u64;
        self.sync();
        let p = &mut self.player;
        let mut input = self.pad.sample();
        input.bind(&mut self.devices, &p.skill_environment.bindings);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut self.devices, &mut p.runtime, true);
        input.apply_context(p, self.devices.primary.window_active);
        p.runtime
            .set_stick(input.stick.filter(|_| !held.is_empty()));
        p.update(self.now, &held, None)?;
        p.apply_local_notifications()?;
        p.objects.advance(self.now, p.runtime.position(), true)?;
        self.sync();
        Ok(())
    }

    /// 等待真实动画和时钟推进。超时时保留状态及槽信息定位原因。
    fn until(&mut self, check: impl Fn(&Self) -> bool) -> Result<()> {
        for _ in 0..2000 {
            if check(self) {
                return Ok(());
            }
            self.step()?;
        }
        anyhow::bail!(
            "超时 {} {:?} {:?}",
            self.now,
            self.player.runtime.action.state,
            self.pad.inspect()
        )
    }

    /// 取第一环实际方向上的槽。环状态来自 shortcut_status。
    fn slot(&self, i: usize) -> &ring::Slot {
        self.pad.rings.groups()[0].slots[i].as_ref().unwrap()
    }

    /// 前三个方向分别对应三项手雷，第四个方向为 C4。第三指在环内选择，不触碰移动和跳跃指。
    fn select(&mut self, i: usize) -> [i32; 2] {
        let [cx, cy, d] = self.pad.ring_layout().1[0];
        let pos = [
            [cx, cy - d / 3],
            [cx + d / 3, cy],
            [cx, cy + d / 3],
            [cx - d / 3, cy],
        ][i];
        assert!(self.pad.event(3, Started, Some([cx, cy])));
        assert!(self.pad.event(3, Moved, Some(pos)));
        assert_eq!(self.pad.rings.groups()[0].selected, Some(i));
        pos
    }

    /// 在一次采样前松手，保留真实设备的短按脉冲。
    fn tap(&mut self, i: usize) -> Result<()> {
        let pos = self.select(i);
        assert!(self.pad.event(3, Ended, Some(pos)));
        self.step()
    }

    /// 取消和长按均不装填，松手才使用技能。装填中第二次滑动不能重复支出。
    fn reload(&mut self, i: usize) -> Result<i32> {
        let id = self.slot(i).id;
        let count = self.player.runtime.skills.skills[&id].static_data(0, None);
        let cost = self.slot(i).mp;
        assert!(cost > 0);
        let before = self.player.usage.mp.value;
        self.select(i);
        assert!(self.pad.event(3, Cancelled, None));
        self.step()?;
        let pos = self.select(i);
        for _ in 0..20 {
            self.step()?;
        }
        assert_eq!(self.player.usage.mp.value, before);
        assert_eq!(self.player.runtime.action.state, CharacterState::Standing);
        assert!(self.pad.event(3, Ended, Some(pos)));
        self.step()?;
        assert_eq!(
            self.player.runtime.action.state.job::<GunnerState>(),
            Some(GunnerState::ReloadGrenade)
        );
        assert_eq!(before - self.player.usage.mp.value, cost);
        self.tap(i)?;
        self.until(|b| b.player.runtime.action.state == CharacterState::Standing)?;
        assert!(self.player.usage.mp.value >= before - cost);
        assert_eq!(self.player.runtime.skill_effects.grenades[i].getRemainLoadNumber(), count);
        assert_eq!((self.slot(i).mp, self.slot(i).reason), (0, None));
        Ok(count)
    }

    /// 在新建的全帧和局部重绘画布上比较移动端 HUD、数字、图标与手势的实绘像素。
    fn draw(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        rules: &DamageRules,
        tag: &str,
        dir: &Option<PathBuf>,
    ) -> Result<()> {
        let mut scene = viewport(assets, self.scene.hud_right_reserve)?;
        scene.elapsed_ms = self.scene.elapsed_ms;
        scene
            .touch_counted_gauges
            .extend(self.player.counted_gauges());
        self.pad.reserve_status_space(&mut scene);
        let mut hud = CNRDBaseInterface::default();
        let status = PlayerStatus::from_player(11, &self.player, rules);
        hud.update_gauges(self.now, status.gauges()?, None)?;
        hud.build(
            &mut scene,
            assets,
            font,
            &Default::default(),
            Some(&status),
            false,
        )?;
        assert!(scene.touch_counted_gauges.is_empty());
        for gauge in self.player.counted_gauges() {
            let frame = scene.find(&format!("counted-frame-{}-0", gauge.slot))?;
            let [x, y] = scene.states[frame.index()].position;
            assert!(scene.touch_clear_of_controls([x, y, 55, 30]));
            for (i, n) in [(1, gauge.stock / 10), (2, gauge.stock % 10)] {
                let digit = scene.find(&format!("counted-digit-{}-{i}", gauge.slot))?;
                let Parameters::Image(image) = &scene.specs[digit.index()] else {
                    panic!("余量数字缺失")
                };
                assert_eq!(image.sprite.frame, n);
                assert_eq!(
                    image.sprite.path.ends_with("number_gray.img"),
                    gauge.highlight_ms < 0
                );
            }
        }
        scene.touch_pad = self.pad.overlay()?;
        let mut frame = Canvas::mobile()?;
        assert_eq!((frame.width, frame.height), (mobile::width() as usize, 480));
        scene.render(assets, font, &mut frame)?;
        let mut redraw = Canvas::mobile()?;
        redraw.begin_frame();
        scene.render_frame(assets, font, &mut redraw)?;
        redraw.finish_frame();
        assert!(redraw.pixels == frame.pixels);
        if let Some(dir) = dir {
            frame.save(&dir.join(format!("{}-{tag}.png", frame.width)))?;
        }
        Ok(())
    }
}

/// 空投和地面余量走同一手雷槽。验证跳跃原触点、重按、系统取消和最后一枚的冷却。
#[test]
fn at_spitfire_mobile_grenades() -> Result<()> {
    let dir = std::env::var_os("DNF_AT_SPITFIRE_TOUCH").map(PathBuf::from);
    if let Some(p) = &dir {
        std::fs::create_dir_all(p)?;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.touch_controls = true;
    assets.equipment()?;
    for name in [
        "game-ui",
        "job",
        "initial-skill",
        "common-skill",
        "skill-quickslot",
        "counted-gauge",
        "gunner-skill",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let rules = DamageRules::load(&assets.pvf)?;
    for (width, height, reserve, i) in
        [(2868, 1320, 0, 0), (2400, 1080, 68, 1), (2340, 1080, 36, 2)]
    {
        mobile::configure(width, height);
        let mut b = Battle::new(&mut assets, 5, reserve)?;
        let count = b.reload(i)?;
        let id = b.slot(i).id;
        b.player.usage.mp.value = 0;
        b.sync();
        assert_eq!(b.slot(i).reason, None);
        assert_eq!(b.slot((i + 1) % 3).reason, Some("mp"));
        b.draw(&mut assets, &mut font, &rules, "loaded", &dir)?;
        let [x, y] = b.pad.geo.at(0);
        let jump = b.pad.geo.at(2);
        assert!(b.pad.event(1, Started, Some([x, y])));
        assert!(b.pad.event(1, Moved, Some([x + 55, y])));
        assert!(b.pad.event(2, Started, Some(jump)));
        b.step()?;
        assert_eq!(b.player.runtime.action.state, CharacterState::Jump);
        b.until(|b| b.player.runtime.action.jump_phase == JumpPhase::Airborne)?;
        b.step()?;
        assert_eq!(b.pad.context.airborne.as_ref().map(|p| p.id), Some(id));
        assert_eq!(b.player.runtime.skill_effects.grenades[i].getRemainLoadNumber(), count);
        b.draw(&mut assets, &mut font, &rules, "jump", &dir)?;
        if i == 1 {
            assert!(b.pad.event(2, Ended, Some(jump)));
            assert!(b.pad.event(2, Started, Some(jump)));
            assert!(b.pad.event(2, Cancelled, None));
            b.step()?;
            assert_eq!(b.player.runtime.skill_effects.grenades[i].getRemainLoadNumber(), count);
            assert!(b.pad.event(2, Started, Some(jump)));
            assert!(b.pad.event(2, Ended, Some(jump)));
            b.step()?;
        } else {
            b.tap(i)?;
            assert!(b.pad.event(2, Ended, Some(jump)));
        }
        assert_eq!(
            b.player.runtime.action.state.job::<GunnerState>(),
            Some(GunnerState::GrenadeAir)
        );
        assert_eq!(b.player.runtime.skill_effects.grenades[i].getRemainLoadNumber(), count - 1);
        assert!(b.pad.event(1, Cancelled, None));
        b.draw(&mut assets, &mut font, &rules, "thrown", &dir)?;
        b.tap(i)?;
        assert_eq!(b.player.runtime.skill_effects.grenades[i].getRemainLoadNumber(), count - 1);
        b.until(|b| {
            b.player.runtime.action.state == CharacterState::Standing && b.slot(i).reason.is_none()
        })?;
        for expected in (0..count - 1).rev() {
            let before = b.player.usage.mp.value;
            b.tap(i)?;
            assert_eq!(b.player.runtime.action.state, CharacterState::Casting);
            assert_eq!(b.player.runtime.skill_effects.grenades[i].getRemainLoadNumber(), expected);
            assert!(b.player.usage.mp.value >= before);
            b.until(|b| b.player.runtime.action.state == CharacterState::Standing)?;
            if expected > 0 {
                let deadline = b.player.runtime.skill_effects.grenades[i].getEndCoolTime();
                assert!(deadline > b.player.runtime.elapsed_ms());
                assert_eq!(b.slot(i).reason, Some("state"));
                b.tap(i)?;
                assert_eq!(b.player.runtime.skill_effects.grenades[i].getRemainLoadNumber(), expected);
                b.until(|b| b.slot(i).reason.is_none())?;
                assert!((0..10).contains(&(b.player.runtime.elapsed_ms() - deadline)));
            }
        }
        assert_eq!(b.slot(i).reason, Some("cooldown"));
        assert!(b.slot(i).remaining_ms > 0);
        assert!(b.player.counted_gauges().next().is_none());
        b.draw(&mut assets, &mut font, &rules, "cooldown", &dir)?;
        b.tap(i)?;
        b.until(|b| b.slot(i).remaining_ms == 0)?;
        b.player.usage.mp.value = 0;
        b.sync();
        assert_eq!(b.slot(i).reason, Some("mp"));
        assert_eq!(b.player.runtime.skill_effects.grenades[i].getRemainLoadNumber(), 0);
    }
    // 56 仍有库存时，77 的准备、投掷和计时应显示在同一行的下一格。
    let mut b = Battle::new(&mut assets, 5, 36)?;
    b.player
        .skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 20,
            ..Default::default()
        });
    b.reload(0)?;
    let skill = &b.player.runtime.skills.skills[&77];
    let [duration, stock] = [1, 2].map(|i| skill.static_data(i, None));
    b.tap(3)?;
    assert_eq!(
        b.player.runtime.action.state.job::<GunnerState>(),
        Some(GunnerState::C4Remote)
    );
    let start = b.now;
    let c4 = b.player.counted_gauges().nth(1).unwrap();
    assert_eq!(
        [c4.slot, c4.icon, c4.duration, c4.stock],
        [1, 12, duration, stock]
    );
    b.draw(&mut assets, &mut font, &rules, "c4-ready", &dir)?;
    b.until(|b| b.player.runtime.action.state == CharacterState::Standing)?;
    let c4 = b.player.counted_gauges().nth(1).unwrap();
    assert_eq!([c4.stock, c4.elapsed], [stock - 1, b.now - start]);
    b.draw(&mut assets, &mut font, &rules, "c4-thrown", &dir)?;
    // 男枪带同一被动和库存跳起时，原跳跃键不替换为空投。
    let mut b = Battle::new(&mut assets, 2, 0)?;
    b.reload(0)?;
    let jump = b.pad.geo.at(2);
    assert!(b.pad.event(2, Started, Some(jump)));
    b.step()?;
    b.until(|b| b.player.runtime.action.jump_phase == JumpPhase::Airborne)?;
    b.step()?;
    assert!(b.pad.context.airborne.is_none());
    assert!(b.slot(0).reason.is_some());
    Ok(())
}
