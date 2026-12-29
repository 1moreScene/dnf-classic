//! 用真实触点和两组技能栏推进漫游的共用射击与体术。
use super::*;
use dnf_game::{
    character::state::CharacterState,
    jobs::{gunner::GunnerState, player::PlayerCharacter},
};
use dnf_pvf::Archive;

struct Ranger {
    p: PlayerCharacter,
    pad: Pad,
    input: BindingInputContext,
    geometry: [[i32; 3]; ring::GROUPS],
}

impl Ranger {
    /// 三个独立触点和一个扩展环，均走快捷栏重排与输入绑定。
    fn new(a: &Archive, job: u8, skills: &[[u8; 2]], slots: [i32; 3]) -> Result<Self> {
        let mut p = PlayerCharacter::load_job(a, job, [320., 300., 0.], 0, 0, 60, 1)?;
        p.runtime.network_identity = Some([0x111, 10000]);
        p.install_skills(a, skills)?;
        let mut geometry = [[0; 3]; ring::GROUPS];
        let entries = &mut p.runtime.skill_input.entries;
        for (i, id) in slots.into_iter().enumerate() {
            let pos = entries.iter().position(|v| *v == Some(id)).unwrap();
            let index = if i == 2 { 8 } else { i };
            entries.swap(pos, usize::from(dnf_protocol::skill::QUICK_SLOTS[index]));
            geometry[Self::group(i)] = [260 + i as i32 * 110, 220, 90];
        }
        let mut pad = Pad::default();
        pad.layout(Some(layout(Mode::Battle(job))));
        let mut b = Self {
            p,
            pad,
            geometry,
            input: BindingInputContext::default(),
        };
        b.step(0)?;
        Ok(b)
    }
    /// 前两格是独立按键，第三格从扩展技能环上滑。
    fn group(i: usize) -> usize {
        if i == 2 { 2 } else { ring::WHEELS + i }
    }
    /// 读取界面实际绘制的状态，不从测试复制技能消耗和计时。
    fn slot(&self, i: usize) -> &ring::Slot {
        self.pad.rings.groups()[Self::group(i)].slots[0]
            .as_ref()
            .unwrap()
    }
    /// 触点从同一个控件抬起，方向轮和技能分别占用自己的触点。
    fn tap(&mut self, i: usize) {
        let [x, y, _] = self.geometry[Self::group(i)];
        assert!(self.pad.event(7, Started, Some([x, y])));
        let pos = if i == 2 { [x, y - 35] } else { [x, y] };
        if i == 2 {
            assert!(self.pad.event(7, Moved, Some(pos)));
        }
        assert!(self.pad.event(7, Ended, Some(pos)));
    }
    /// 同步技能栏、采样触点并经本地接收器提交动作。
    fn step(&mut self, now: i32) -> Result<Option<Vec<i32>>> {
        let p = &mut self.p;
        self.pad
            .sample()
            .bind(&mut self.input, &p.skill_environment.bindings);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut self.input, &mut p.runtime, true);
        p.update(now, &held, None)?;
        let request = p.runtime.pending_request().map(|q| q.arguments.clone());
        p.apply_local_notifications()?;
        self.pad
            .rings
            .sync(p, true, std::array::from_fn(|i| i as u8), self.geometry);
        Ok(request)
    }
}

/// 20 的图标与命令独立，冷却时长、倒计时和 MP 均须与当前 5 同步。同时保持下方向。
#[test]
fn gunner_ranger_touch_shot() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [2, 5] {
        for i in [0, 2] {
            let mut b = Ranger::new(&a, job, &[[5, 3], [20, 1], [11, 1], [24, 1]], [5, 11, 20])?;
            let mana = b.p.usage.mp.value;
            let mp = b.slot(0).mp;
            assert!(mp > 0);
            assert_eq!(mp, b.slot(2).mp);
            let [x, y] = layout(Mode::Battle(job)).center;
            assert!(b.pad.event(6, Started, Some([x, y])));
            assert!(b.pad.event(6, Moved, Some([x, y + 65])));
            b.tap(i);
            assert_eq!(b.step(10)?, Some(vec![1, if i == 2 { 20 } else { 5 }]));
            assert_eq!(b.p.usage.mp.value, mana - mp);
            let duration = b.slot(0).duration_ms;
            assert!(duration > 0);
            for now in [20, 70, 120] {
                b.step(now)?;
                for slot in [b.slot(0), b.slot(2)] {
                    assert_eq!(slot.reason, Some("cooldown"));
                    assert_eq!(slot.duration_ms, duration);
                    assert_eq!(slot.remaining_ms, duration - (now - 10));
                }
            }
            assert!(b.pad.event(6, Cancelled, None));
        }
    }
    Ok(())
}

/// 3 → 7 → 47 走手机独立键与扩展环。32 的两个等级列在对应攻击对象上分别消费。
#[test]
fn gunner_ranger_touch_triple() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [2, 5] {
        let mut b = Ranger::new(&a, job, &[[3, 20], [7, 20], [32, 1], [47, 5]], [3, 7, 47])?;
        let data = &mut b.p.runtime.skills.skills.get_mut(&32).unwrap().data;
        data.level_info[0][0] = 31;
        data.level_info[1][0] = 47;
        b.tap(0);
        b.step(1)?;
        assert_eq!(
            b.p.runtime.action.state.job::<GunnerState>(),
            Some(GunnerState::Windmill)
        );
        b.step(2)?;
        assert_eq!(b.slot(1).reason, None);
        b.tap(1);
        b.step(3)?;
        assert_eq!(
            b.p.runtime.action.state.job::<GunnerState>(),
            Some(GunnerState::FastKnee)
        );
        let percent = b.p.runtime.skills.skills[&7]
            .attack_percent(6, Some(&mut b.p.skill_environment.modifier));
        assert_eq!(
            b.p.runtime.resources.motions.attack.damage_bonus,
            131 * percent / 100 - 100
        );
        b.step(4)?;
        assert_eq!(b.slot(2).reason, None);
        b.tap(2);
        assert_eq!(b.step(5)?, Some(vec![1, 47]));
        assert_eq!(b.p.runtime.action.state, CharacterState::NormalAttack);
        for now in (15..1005).step_by(10) {
            b.step(now)?;
            if !b.p.objects.instances.is_empty() {
                break;
            }
        }
        let percent = b.p.runtime.skills.skills[&47]
            .attack_percent(2, Some(&mut b.p.skill_environment.modifier));
        assert_eq!(
            b.p.objects.instances[0]
                .attack
                .as_ref()
                .unwrap()
                .damage_bonus,
            147 * percent / 100 - 100
        );
    }
    Ok(())
}
