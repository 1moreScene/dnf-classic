//! 独立键、技能环、摇杆、射击、转身和收招均走触摸设备，不直接设置角色状态。
use super::*;
use dnf_game::{
    character::state::CharacterState,
    jobs::{gunner::GunnerState, player::PlayerCharacter},
};
use dnf_pvf::{Archive, KeyMaterial};

struct GunnerPad {
    pad: Pad,
    actor: PlayerCharacter,
    devices: BindingInputContext,
    group: usize,
    layout: Layout,
}

impl GunnerPad {
    /// 普通栏独立键与扩展栏扇区各安装一份真实快捷键。
    fn new(a: &Archive, job: u8, skill: u8, direct: bool) -> Result<Self> {
        let mut actor = PlayerCharacter::load_job(a, job, [320., 300., 0.], 0, 0, 60, 1)?;
        actor.install_skills(a, &[[skill, 1]])?;
        actor.runtime.network_identity = Some([0x111, 11]);
        actor
            .skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 1,
                ..Default::default()
            });
        let entries = &mut actor.runtime.skill_input.entries;
        let index = entries
            .iter()
            .position(|x| *x == Some(i32::from(skill)))
            .unwrap();
        let pos = if direct { 0 } else { 8 };
        entries.swap(index, dnf_protocol::skill::QUICK_SLOTS[pos].into());
        let layout = layout(Mode::Battle(job));
        let mut pad = Pad::default();
        pad.layout(Some(layout));
        let mut b = Self {
            actor,
            pad,
            devices: Default::default(),
            group: if direct { ring::WHEELS } else { pos / 4 },
            layout,
        };
        b.sync();
        assert_eq!(b.slot().reason, None);
        Ok(b)
    }

    /// 触点前后均使用正式冷却和可用性计算。
    fn sync(&mut self) {
        let mut geometry = [[0; 3]; ring::GROUPS];
        geometry[self.group] = [300, 220, 100];
        self.pad.rings.sync(
            &mut self.actor,
            true,
            std::array::from_fn(|i| i as u8),
            geometry,
        );
    }

    /// 获取界面所用的槽，检查最后一枚无色小晶块消耗后的按键。
    fn slot(&self) -> &ring::Slot {
        self.pad.rings.groups()[self.group].slots[0]
            .as_ref()
            .unwrap()
    }

    /// 同一帧手指按下并抬起，技能环还需划入上扇区。
    fn tap(&mut self) {
        let mut point = [300, 220];
        assert!(self.pad.event(7, Started, Some(point)));
        if self.group != ring::WHEELS {
            point[1] -= 35;
            assert!(self.pad.event(7, Moved, Some(point)));
        }
        assert!(self.pad.event(7, Ended, Some(point)));
    }

    /// 保留正在移动的另一根手指，完整采样两路设备后再提交本地通知。
    fn step(&mut self, now: i32) -> Result<Option<Vec<i32>>> {
        self.sync();
        let p = &mut self.actor;
        self.pad
            .sample()
            .bind(&mut self.devices, &p.skill_environment.bindings);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut self.devices, &mut p.runtime, true);
        p.update(now, &keys, None)?;
        let args = p.runtime.pending_request().map(|v| v.arguments.clone());
        p.apply_local_notifications()?;
        self.sync();
        Ok(args)
    }
}

/// 走射过程中可并发移动、连续点射、转身；低 MP 且耗尽晶块仍可用技能键解除，收招才开始冷却。
#[test]
fn gunner_ranger_rapid_touch_walk() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for (job, direct) in [(2, true), (5, false)] {
        let mut b = GunnerPad::new(&a, job, 15, direct)?;
        b.tap();
        assert_eq!(b.step(1)?, Some(vec![15]));
        let used = b.actor.skill_environment.inventory.take_request().unwrap();
        assert_eq!(used[0].id, 3037);
        b.actor.usage.mp.value = 0;
        let start = b.actor.runtime.position();
        let facing = b.actor.runtime.resources.facing;
        assert!(b.pad.event(1, Started, Some(b.layout.center)));
        assert!(b.pad.event(1, Moved, Some([86, b.layout.center[1]])));
        let mut shots = vec![];
        for now in (21..1801).step_by(20) {
            if now % 120 == 21 {
                let point = b.layout.buttons[0];
                assert!(b.pad.event(2, Started, Some(point)));
                assert!(b.pad.event(2, Ended, Some(point)));
            }
            // 741 同时点射与转身，4E8140 先注册的攻击获得 B47290 本帧唯一匹配。
            // 保持摇杆和连续点射节拍，在下两个采样间松开后再点一次 Z。
            if matches!(now, 741 | 781) {
                let point = b.layout.buttons[2];
                assert!(b.pad.event(3, Started, Some(point)));
                assert!(b.pad.event(3, Ended, Some(point)));
            }
            b.step(now)?;
            if now == 741 {
                assert_eq!(facing, b.actor.runtime.resources.facing);
            }
            if now == 781 {
                assert_eq!(facing.opposite(), b.actor.runtime.resources.facing);
            }
            assert_eq!(
                b.actor.runtime.action.state.job::<GunnerState>(),
                Some(GunnerState::WalkShoot)
            );
            assert_eq!(b.slot().reason, None);
            assert_eq!(b.slot().remaining_ms, 0);
            for o in &mut b.actor.objects.instances {
                if let Some(p) = o.take_creation(0x111) {
                    shots.push(p.motion.right);
                }
            }
        }
        assert_ne!(start[0], b.actor.runtime.position()[0]);
        assert_ne!(facing, b.actor.runtime.resources.facing);
        assert!(shots.contains(&true) && shots.contains(&false), "{shots:?}");
        assert!(b.pad.event(1, Ended, None));
        b.tap();
        b.step(1801)?;
        assert_eq!(b.actor.runtime.action.state, CharacterState::Standing);
        assert!(b.slot().remaining_ms > 0);
        assert!(b.actor.skill_environment.inventory.take_request().is_none());
    }
    Ok(())
}

/// 多重爆头从触摸侧通过相同方向键进入上射，不修改状态参数。
#[test]
fn gunner_ranger_rapid_touch_multi() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for (job, direct) in [(5, true), (2, false)] {
        let mut b = GunnerPad::new(&a, job, 72, direct)?;
        b.tap();
        assert_eq!(b.step(1)?, Some(vec![0]));
        let mut aimed = false;
        for now in (21..2501).step_by(20) {
            if now % 80 == 21 {
                assert!(b.pad.event(1, Started, Some(b.layout.center)));
                assert!(b.pad.event(
                    1,
                    Moved,
                    Some([b.layout.center[0], b.layout.center[1] - 80])
                ));
            }
            if now % 80 == 61 {
                assert!(b.pad.event(1, Ended, None));
            }
            if b.step(now)? == Some(vec![1, 2]) {
                aimed = true;
                break;
            }
        }
        assert!(aimed);
    }
    Ok(())
}
