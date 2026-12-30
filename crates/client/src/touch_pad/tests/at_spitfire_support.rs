//! 弹药支援以实际触控技能环和摇杆生成选择，不在回放中填入目标身份。
use super::*;
use dnf_game::jobs::player::PlayerCharacter;
use dnf_protocol::nudp::PeerMessage;

#[derive(Default)]
pub(crate) struct Support {
    pad: Pad,
    keys: BindingInputContext,
}

impl Support {
    /// 第一技能环的上划松手走当前角色快捷键，不占用摇杆触点。
    pub(crate) fn start(&mut self, p: &mut PlayerCharacter, id: i32) {
        let job = p.skill_environment.job as u8;
        self.pad
            .layout(Some(Layout::placed(Mode::Battle(job), &self.pad.geo)));
        let slots = &mut p.runtime.skill_input.entries;
        let from = slots.iter().position(|s| *s == Some(id)).unwrap();
        slots.swap(from, dnf_protocol::skill::QUICK_SLOTS[0].into());
        let (order, geometry) = self.pad.ring_layout();
        self.pad.rings.sync(p, true, order, geometry);
        assert_eq!(self.pad.rings.groups()[0].slots[0].as_ref().unwrap().id, id);
        let [x, y, d] = geometry[0];
        let point = Some([x, y - d / 3]);
        assert!(self.pad.event(3, Started, Some([x, y])));
        assert!(self.pad.event(3, Moved, point));
        assert!(self.pad.event(3, Ended, point));
    }

    /// 对准真实宽屏几何，将与选人共用的摇杆、技能环和当前冷却交给 HUD 绘制。
    pub(crate) fn show(&mut self, scene: &mut crate::scene::Scene, p: &mut PlayerCharacter) -> Result<()> {
        let job = p.skill_environment.job as u8;
        self.pad.prepare(scene, Some(Mode::Battle(job)), false, job);
        self.pad.sync_context(scene, p, true);
        let (order, geometry) = self.pad.ring_layout();
        self.pad.rings.sync(p, true, order, geometry);
        scene.hud_layout.end = scene.states.len();
        scene.touch_pad = self.pad.overlay()?;
        assert!(scene.touch_pad.is_some());
        Ok(())
    }

    /// 移动、释放和取消都由摇杆自身管理，检查每个方向的按下沿。
    pub(crate) fn direction(&mut self, phase: TouchPhase, [dx, dy]: [i32; 2]) {
        let [x, y] = self.pad.geo.at(0);
        if phase == Moved {
            assert!(self.pad.event(7, Started, Some([x, y])));
        }
        assert!(self.pad.event(7, phase, Some([x + dx, y + dy])));
    }

    /// 与副本输入同序，保留 05h 供实景 NUDP 往返和重复投递验证。
    pub(crate) fn frame(
        &mut self,
        p: &mut PlayerCharacter,
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        let mut input = self.pad.sample();
        input.bind(&mut self.keys, &p.skill_environment.bindings);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut self.keys, &mut p.runtime, true);
        input.apply_context(p, self.keys.primary.window_active);
        p.runtime
            .set_stick(input.stick.filter(|_| !held.is_empty()));
        p.update(now, &held, None)?;
        p.apply_notifications(Some(out))?;
        Ok(())
    }
}

/// 4ED814 边界不可选，空缺的队员不能挪走另一队员原有的方向。
#[test]
fn at_spitfire_support_touch() -> Result<()> {
    let a = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (slot, direction) in [(0, 0), (1, 1), (2, 2), (3, 3), (3, 2)] {
        let delta = [[0, -60], [60, 0], [0, 60], [-60, 0]][direction];
        let mut caster = PlayerCharacter::load_job(&a, 5, [300., 300., 0.], 0, 0, 60, 4)?;
        let own = [0x111, 11];
        let target = [0x111, 12];
        caster.runtime.network_identity = Some(own);
        caster.install_skills(&a, &[[31, 1], [82, 1]])?;
        let skill = caster.runtime.skills.skills.get_mut(&31).unwrap();
        skill.data.static_data[1] = 321;
        let row = &mut skill.data.level_info;
        row[1][0] = 4012;
        caster.update(0, &Default::default(), None)?;
        let mut users = [
            (own, [300, 300, 0], 5),
            ([0x111, 13], [300, 300, 0], 2),
            ([0x111, 14], [300, 300, 0], 5),
            (target, [460, 300, 0], 2),
        ];
        users.swap(3, slot);
        if slot != direction {
            // 非神枪手占用原第二席时，第三、四席分别使用右、下。
            users[1].2 = 3;
        }
        caster.set_party_members(users);
        let mut touch = Support::default();
        touch.start(&mut caster, 31);
        let mut out = vec![];
        let mut now = 0;
        while caster.runtime.personal_cast().is_none() && now < 2000 {
            now += 10;
            touch.frame(&mut caster, now, &mut out)?;
        }
        let info = caster.runtime.personal_cast().unwrap();
        assert_eq!(info.range, 160);
        assert_eq!(info.targets[[2, 1, 3, 0][direction]], Some((target, 160)));
        if slot != direction {
            assert!(info.targets[0].is_none());
            assert!(!info.targets.iter().flatten().any(|(id, _)| id[1] == 13));
        }
        touch.direction(Moved, delta);
        touch.frame(&mut caster, now + 10, &mut out)?;
        assert!(caster.runtime.take_party_effect().is_none());
        touch.direction(Cancelled, [0; 2]);
        touch.frame(&mut caster, now + 20, &mut out)?;
        users[slot].1[0] -= 1;
        caster.set_party_members(users.into_iter().filter(|row| row.0[1] != 13));
        touch.direction(Moved, delta);
        touch.frame(&mut caster, now + 30, &mut out)?;
        touch.direction(Ended, [0; 2]);
        let gift = caster
            .runtime
            .take_party_effect()
            .expect("方向未确认弹药支援");
        assert_eq!(gift.target, target);
        let mut other = PlayerCharacter::load_job(&a, 2, [459., 300., 0.], 0, 0, 60, 0)?;
        other.runtime.network_identity = Some(target);
        assert!(other.runtime.apply_party_effect(gift, now + 30));
        assert!(
            other
                .runtime
                .common_skills
                .timed_statuses(now + 30)
                .any(|(id, duration, _)| id == 31 && duration == 4012)
        );
        assert!(caster.runtime.take_party_effect().is_none());
    }
    Ok(())
}
