use super::*;

struct Scene {
    skill: bool,
    state: i32,
    calls: usize,
}
impl Environment for Scene {
    /// 让目标处于真实巴黎脚本的骑乘攻击范围。
    fn context(&mut self) -> Context {
        self.calls += 1;
        Context {
            from: [0; 3],
            to: [10, 0, 0],
            right: true,
            hp: [90, 100],
            level: 60,
            state: 0,
            target_state: self.state,
            random: 0,
            command: -1,
        }
    }
    /// 此分支不读 MP。
    fn mp(&self) -> [i32; 2] {
        panic!()
    }
    /// 此分支不读扣血事件。
    fn previous_hp(&self) -> Option<i32> {
        panic!()
    }
    /// 此分支不抽取概率。
    fn random(&mut self) -> u32 {
        panic!()
    }
    /// 此分支不检查冷却。
    fn cooling(&self, _: usize) -> bool {
        panic!()
    }
    /// 此分支不枚举其他对象。
    fn query(&self, _: Query) -> Option<i32> {
        panic!()
    }
    /// 只提供脚本请求的两个技能条件。
    fn operation(&mut self, op: Operation) -> Option<f32> {
        match op {
            Operation::CheckUseSkill(38) => Some(i32::from(self.skill) as f32),
            Operation::CheckUseSkill(14) => Some(0.),
            _ => panic!("{op:?}"),
        }
    }
}

/// 分支只有不同的非装备键时可以合流，穿入不同装备时不能在副本上猜测。
#[test]
fn ai_mixed_equipment() {
    use Instruction::{Input as Key, Jump, Switch};
    let key = |code| {
        Key(Input {
            code,
            hold: 20,
            check: 0,
            wait: Wait::Time(30),
        })
    };
    let mut source = Program(vec![
        key(0x100),
        Switch(vec![(5000, 2), (10000, 5)]),
        key(0x2e),
        key(0x2f),
        Jump(7),
        key(0),
        key(0x2f),
        key(0x30),
    ]);
    let project = |p: &Program| Controller::equipment_program(p, |s| (1..=2).contains(&s));
    let replay = project(&source).unwrap();
    let codes = replay
        .0
        .iter()
        .map(|op| {
            let Key(i) = op else { panic!() };
            assert_eq!(i.wait, Wait::Time(30));
            i.code
        })
        .collect::<Vec<_>>();
    assert_eq!(codes, [0x86, 0x86, 0x2f, 0x30]);
    source.0[6] = key(0x30);
    assert!(project(&source).is_none());
    source.0[0] = key(0x30);
    assert_eq!(project(&source).unwrap().0.len(), 1);
}

/// 原档受击换装只允许对应的纯数字键，异常优先分支、边界重复值和缺件均不能启动。
#[test]
fn ai_equipment_events() -> Result<()> {
    let pvf = crate::test_archive()?;
    let values = OperatingValues::load(&pvf)?;
    for (path, threshold, slots) in [
        ("swordman/siran/siran", 70, 0..1),
        ("swordman/sayoung/sayoung", 40, 1..6),
        ("swordman/sayoung/sayoung_grim", 40, 1..6),
        ("gunner/reonidas/reonidas", 30, 1..5),
    ] {
        let path = format!("aicharacter/{path}.aic");
        let scripts = Scripts::load(&pvf, &values, &path, 0)?;
        let mut ai = Controller::new(Arc::new(scripts), 0);
        let hp = [threshold, 100];
        let valid = |i| slots.contains(&i);
        assert!(
            ai.mirror_equipment(0, threshold, hp, |_| Some(false), valid)
                .is_none()
        );
        assert!(
            ai.mirror_equipment(0, 100, hp, |_| Some(false), |_| false)
                .is_none()
        );
        if threshold == 40 {
            for status in [3, 16] {
                assert!(
                    ai.mirror_equipment(0, 100, hp, |i| Some(i == status), valid)
                        .is_none()
                );
            }
        }
        assert!(!ai.playing());
        assert!(
            ai.mirror_equipment(1, 100, hp, |_| Some(false), valid)
                .is_some(),
            "{path}"
        );
        let mut keys = Vec::new();
        for now in (1..1000).step_by(16) {
            if let Some(input) = ai.advance_input(now, 0, || panic!("unexpected random"))? {
                keys.push((input.code - 0x2e) as usize);
            }
        }
        assert_eq!(keys, slots.collect::<Vec<_>>(), "{path}");
        assert!(!ai.playing());
    }
    Ok(())
}

/// 同一份真实模板分别驱动分支边界、导入返回和多次循环。
#[test]
fn ai_key_programs() -> Result<()> {
    let pvf = crate::test_archive()?;
    let values = OperatingValues::load(&pvf)?;
    let start = |path: &str, file: &str| -> Result<Controller> {
        let scripts = Arc::new(Scripts::load(&pvf, &values, path, 0)?);
        let i = scripts
            .character
            .keys
            .iter()
            .position(|k| k.file.ends_with(file))
            .context("missing test key")?;
        let mut ai = Controller::new(scripts, 0);
        ai.select(i.try_into()?, 1).context("failed to start key")?;
        Ok(ai)
    };
    for (roll, code) in [
        (0, Some(-6)),
        (999, Some(-6)),
        (1000, Some(0x4e)),
        (4999, Some(0x4e)),
        (5000, None),
        (9999, None),
    ] {
        let mut ai = start("aicharacter/priest/deius/deius.aic", "/10step.key")?;
        assert_eq!(ai.advance_input(1, 0, || roll)?.map(|i| i.code), code);
        assert_eq!(ai.playing(), code.is_some());
    }
    let mut ai = start(
        "aicharacter/swordman/aganzo_friend/aganzo_friend.aic",
        "/f.key",
    )?;
    for n in 0..10 {
        let i = ai.advance_input(1 + n * 200, 0, || panic!())?.unwrap();
        assert_eq!(i.code, if n % 2 == 0 { -5 } else { 0x3c });
        if n % 2 == 0 {
            assert_eq!(i.keys(true, Some(([5, 8], [5, 9])), 0), [0, 3]);
        }
    }
    assert!(ai.advance_input(2001, 0, || panic!())?.is_none() && !ai.playing());
    let mut ai = start("aicharacter/_weresist/gunner/choa/body.aic", "/genari.key")?;
    assert_eq!(ai.advance_input(1, 0, || 0)?.unwrap().code, -9);
    assert_eq!(ai.stack.len(), 2);
    for n in 1..100 {
        if !ai.playing() {
            break;
        }
        ai.advance_input(1 + n * 1000, 0, || 0)?;
    }
    assert!(!ai.playing());
    Ok(())
}

/// 使用非数字返回值、真实按键文件和 4D1175 的移动分支验证控制器。
#[test]
fn ai_character_keys() -> Result<()> {
    let pvf = crate::test_archive()?;
    let path = "aicharacter/fighter/slummyprincessparis/slummyprincessparis_grim.aic";
    let scripts = Arc::new(Scripts::load(&pvf, &OperatingValues::load(&pvf)?, path, 0)?);
    let mut scene = Scene {
        skill: true,
        state: 4,
        calls: 0,
    };
    let mut ai = Controller::new(scripts.clone(), 100);
    let key = ai.think(100, &mut scene).context("missing key")?;
    let selected = &scripts.character.keys[key];
    assert_eq!(selected.name, "Enchant_Poison");
    assert!(pvf.read(&selected.file)?.starts_with(b"[input]"));
    assert_eq!(scene.calls, 1);
    let first = ai.advance_input(100, 0, || panic!())?.unwrap();
    assert_eq!((first.code, first.hold), (0x86, 30));
    assert_eq!(ai.advance_input(400, 0, || panic!())?, None);
    assert_eq!(ai.advance_input(401, 3, || panic!())?, None);
    let skill = ai.advance_input(402, 6, || panic!())?.unwrap();
    assert_eq!((skill.code, skill.hold), (0x100 + 38, 50));
    assert_eq!(ai.advance_input(603, 0, || panic!())?, None);
    assert_eq!(ai.current, None);
    let mut ai = Controller::new(scripts.clone(), 100);
    assert_eq!(ai.think(100, &mut scene), Some(key));
    ai.finish(key);
    scene.skill = false;
    assert_eq!(ai.think(399, &mut scene), None);
    assert_eq!(scene.calls, 2);
    assert_eq!(ai.think(400, &mut scene), None);
    assert_eq!((ai.movement, ai.destination), (Some(1), Some(0)));
    let disk = scripts
        .character
        .keys
        .iter()
        .position(|key| key.name == "Double_Disk")
        .unwrap();
    assert_eq!(ai.select(disk as i32, 500), Some(disk));
    ai.finish(disk);
    assert_eq!(ai.select(disk as i32, 5499), None);
    assert_eq!(ai.select(disk as i32, 5500), Some(disk));
    assert!(!Controller::new(scripts, 500).cooling(disk, 501));
    Ok(())
}
