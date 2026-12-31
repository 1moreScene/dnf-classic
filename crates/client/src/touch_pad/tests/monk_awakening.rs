//! 神之手在技能环、独立键及摇杆上使用实际 13、移动派生、追加打击和四次觉醒按键。
use super::{Result, spitfire::Fingers};
use dnf_game::{character::state::CharacterState, jobs::player::PlayerCharacter};
use dnf_pvf::Archive;

struct Touch {
    p: PlayerCharacter,
    fingers: Fingers,
    now: i32,
    stages: Vec<(i32, Vec<i32>)>,
}

impl Touch {
    /// 技能栏与库存通过角色接口装入。由触点实际发动意念驱动，再进入离手状态。
    fn start(a: &Archive, direct: bool, weapon: usize) -> Result<Self> {
        let mut p = PlayerCharacter::load_job(a, 4, [400., 230., 0.], weapon, 0, 60, 2)?;
        let owner = [0x111, 7];
        p.runtime.network_identity = Some(owner);
        p.objects.install_scene(owner, false, [].into());
        p.install_skills(
            a,
            &[
                [2, 1],
                [3, 1],
                [8, 1],
                [13, 1],
                [14, 10],
                [17, 10],
                [56, 1],
                [57, 1],
                [58, 1],
                [61, 1],
                [77, 1],
                [78, 1],
                [87, 1],
                [90, 1],
            ],
        )?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 73,
                id: 3037,
                additional: 5,
                ..Default::default()
            });
        p.update(0, &Default::default(), None)?;
        let mut t = Self {
            p,
            fingers: Fingers::for_job(direct, 4),
            now: 0,
            stages: vec![],
        };
        t.tick(13, Some(false), None, None)?;
        while t.now < 1200 {
            t.tick(13, None, None, None)?;
        }
        assert!(!t.p.runtime.resources.motions.isCarryWeapon());
        assert_eq!(t.p.runtime.action.state, CharacterState::Standing);
        t.stages.clear();
        Ok(t)
    }

    /// 同帧可以既移动又点技能。取消只放开对应触点，摇杆与普攻的按下沿由独立设备记录。
    fn tick(
        &mut self,
        id: i32,
        tap: Option<bool>,
        stick: Option<i32>,
        attack: Option<bool>,
    ) -> Result<()> {
        self.now += 10;
        let p = &mut self.p;
        self.fingers.sync(p, id);
        if let Some(cancel) = tap {
            self.fingers.skill(true, false);
            self.fingers.skill(false, cancel);
        }
        let ctx = self.fingers.sample(p, stick, attack);
        let held = p
            .skill_environment
            .bindings
            .sample(ctx, &mut p.runtime, true);
        p.runtime
            .set_stick(self.fingers.stick.filter(|_| !held.is_empty()));
        p.update(self.now, &held, None)?;
        if let Some(q) = p.runtime.pending_request() {
            self.stages
                .push((q.state.native_code(), q.arguments.clone()));
        }
        p.apply_local_notifications()
    }
}

/// 原版独立键和环形菜单均走同一移动派生与按下沿，摆动派生使用技巧精通。
#[test]
fn monk_weave_touch() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (n, (source, next)) in [(2, 56), (2, 57), (2, 58), (3, 56), (3, 57), (3, 58)]
        .into_iter()
        .enumerate()
    {
        let mut t = Touch::start(&a, n % 2 == 0, n % 5)?;
        t.tick(source, Some(true), None, None)?;
        assert_eq!(t.p.runtime.action.state, CharacterState::Standing);
        t.tick(source, Some(false), None, None)?;
        assert_eq!(
            t.p.runtime.action.state.native_code(),
            if source == 2 { 21 } else { 22 }
        );
        t.tick(next, None, None, None)?;
        t.tick(
            next,
            Some(false),
            Some(if n % 2 == 0 { 60 } else { -60 }),
            None,
        )?;
        assert_eq!(
            t.p.runtime.action.state.native_code(),
            28,
            "{source} {next} {:?}",
            t.stages
        );
        assert_eq!(t.p.runtime.action.first_state_argument, Some(next));
        t.tick(next, None, Some(0), None)?;
        assert!(t.fingers.stick.is_none());
    }
    Ok(())
}

/// 77 在第 2 帧前缓存触点，78 连按与收招再次输入共用真实冷却中的快捷键。
#[test]
fn monk_additional_touch() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for id in [77, 78] {
        for direct in [true, false] {
            let mut t = Touch::start(&a, direct, 2)?;
            let code = if id == 77 { 44 } else { 45 };
            t.tick(id, Some(false), None, None)?;
            assert_eq!(t.p.runtime.action.state.native_code(), code);
            let mut finish = false;
            while t.now < 8000 && t.p.runtime.action.state.native_code() == code {
                let phase = t.p.runtime.action.first_state_argument;
                let frame =
                    t.p.runtime
                        .resources
                        .motions
                        .motion_snapshot()
                        .unwrap()
                        .frame;
                let tap = if id == 77 {
                    t.now == 1220
                } else if phase == Some(0) {
                    t.now % 70 == 0
                } else if phase == Some(1) && frame >= 2 && !finish {
                    finish = true;
                    true
                } else {
                    false
                };
                t.tick(
                    id,
                    tap.then_some(false),
                    (t.now == 1220).then_some(60),
                    None,
                )?;
            }
            let phases: Vec<_> = t
                .stages
                .iter()
                .filter(|s| s.0 == code)
                .map(|s| s.1[0])
                .collect();
            assert_eq!(phases, if id == 77 { vec![0, 1] } else { vec![0, 1, 2] });
            t.tick(id, None, Some(0), None)?;
        }
    }
    Ok(())
}

/// 控制端按真实帧号交替使用技能与普攻。手指滑出取消、摇杆持续、松手和同帧双按不能多扣无色。
#[test]
fn monk_awakening_touch() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for direct in [true, false] {
        let mut t = Touch::start(&a, direct, 3)?;
        t.tick(90, Some(true), None, None)?;
        assert!(t.p.skill_environment.inventory.take_request().is_none());
        t.tick(90, Some(false), None, None)?;
        assert_eq!(t.p.runtime.action.state.native_code(), 50);
        let mut pressed = [false; 4];
        let mut attack = false;
        while t.now < 9000 && t.p.runtime.action.state.native_code() == 50 {
            let phase = t.p.runtime.action.first_state_argument.unwrap() as usize;
            let frame =
                t.p.runtime
                    .resources
                    .motions
                    .motion_snapshot()
                    .unwrap()
                    .frame;
            let trigger = phase < 4 && !pressed[phase] && frame >= [10, 3, 2, 4][phase];
            if trigger {
                pressed[phase] = true;
            }
            let next = trigger && matches!(phase, 1 | 3);
            t.tick(
                90,
                (trigger && phase != 1).then_some(false),
                (trigger && phase == 0).then_some(-60),
                (attack != next).then_some(next),
            )?;
            attack = next;
        }
        assert_eq!(pressed, [true; 4]);
        let args: Vec<_> = t
            .stages
            .iter()
            .filter(|s| s.0 == 50)
            .map(|s| s.1.clone())
            .collect();
        assert_eq!(
            args,
            vec![vec![0], vec![1, 1], vec![2, 1], vec![3, 1], vec![4, 1]]
        );
        let items = t.p.skill_environment.inventory.take_request().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!((items[0].id, items[0].amount), (3037, 5));
        t.tick(90, None, Some(0), None)?;
        assert!(t.fingers.stick.is_none());
    }
    Ok(())
}

/// 虎袭尚未抓人时，滑出取消不能启动被动。直拳冲击由下一次真实按键获得减耗与表盘。
#[test]
fn monk_dryout_touch() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    // 念珠的物理 MP 倍率转单精度后，在低级直拳上可能与优惠后截断到同一整数。
    // 两种触控路径分别使用十字架和念珠，前者另要求实际少扣 MP。
    for (direct, weapon) in [(true, 0), (false, 1)] {
        let mut t = Touch::start(&a, direct, weapon)?;
        let key = if direct { 0 } else { 8 };
        t.fingers.sync(&mut t.p, 61);
        let full = t.p.shortcut_status(61, key).mp;
        t.tick(8, Some(false), None, None)?;
        assert_eq!(t.p.runtime.action.state.native_code(), 25);
        t.tick(61, Some(true), None, None)?;
        assert!(!t.p.runtime.skills.skills[&87].isInCoolTime(t.now));
        let preview = t.p.shortcut_status(61, key);
        assert_eq!(preview.reason, None);
        let skills = &t.p.runtime.skills.skills;
        let dry = &skills[&87];
        let env = &mut t.p.skill_environment;
        let reduction = dry.level_data(0, dry.level, Some(&mut env.modifier));
        let mut owner = env.owner();
        owner.skill_mp_multiplier *= (f64::from(100 - reduction) * f64::from(0.01_f32)) as f32;
        let expected = skills[&61].mp_cost(-1, Some(&mut owner))?;
        assert_eq!(preview.mp, expected, "weapon={weapon} full={full}");
        assert!(preview.mp > 0 && preview.mp <= full);
        if weapon == 0 {
            assert!(preview.mp < full);
        }
        let mp = t.p.usage.mp.value;
        t.tick(61, Some(false), Some(60), None)?;
        assert_eq!(t.p.runtime.action.state.native_code(), 29);
        assert_eq!(t.p.usage.mp.value, mp - preview.mp);
        assert!(t.p.runtime.skills.skills[&87].isInCoolTime(t.now));
        assert!(
            t.p.counted_gauges()
                .any(|g| g.icon == 0x18 && g.highlight_ms < 0)
        );
        t.tick(61, None, Some(0), None)?;
        assert!(t.p.shortcut_status(77, key).reason.is_some());
    }
    Ok(())
}
