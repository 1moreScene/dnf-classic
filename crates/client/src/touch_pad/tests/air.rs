//! 用角色的设备采样、起跳动作和本地通知检查空中入口，不手动设置跳跃阶段或技能允许位。
use super::*;
use dnf_game::{
    character::state::{CharacterState, JumpMode, JumpPhase},
    jobs::player::PlayerCharacter,
};
use dnf_pvf::{Archive, KeyMaterial};

struct Air {
    player: PlayerCharacter,
    devices: BindingInputContext,
    now: i32,
}

impl Air {
    /// 按职业装入真实技能表，保持技能分配结果，不把测试技能搬进快捷栏。
    fn new(a: &Archive, job: u8, skills: &[[u8; 2]]) -> Result<Self> {
        let (weapon, growth) = match job {
            1 => (0, 2),
            3 => (4, 1),
            _ => (0, 1),
        };
        let mut player =
            PlayerCharacter::load_job(a, job, [300., 230., 0.], weapon, 0, 60, growth)?;
        player.install_skills(a, skills)?;
        player.runtime.network_identity = Some([0x111, 23]);
        Ok(Self {
            player,
            devices: Default::default(),
            now: 0,
        })
    }

    /// 记录控制端真实提交的参数，再通过本地接收切换状态、扣费及创建被动对象。
    fn frame(
        &mut self,
        jump: bool,
        skill: Option<i32>,
    ) -> Result<Option<(CharacterState, Vec<i32>)>> {
        self.now += 10;
        let p = &mut self.player;
        let b = &mut p.skill_environment.bindings;
        self.devices
            .primary
            .set_key(b.keys[&(LogicalKey::Jump as i32)].key, jump);
        let keys = b.sample(&mut self.devices, &mut p.runtime, true);
        p.context_input(skill, skill.is_some());
        p.update(self.now, &keys, None)?;
        let request = p
            .runtime
            .pending_request()
            .map(|q| (q.state, q.arguments.clone()));
        p.apply_local_notifications()?;
        Ok(request)
    }

    /// 起跳前与准备帧都不能替换跳跃键，离地由角色动画帧触发。
    fn jump(&mut self) -> Result<()> {
        assert_eq!(self.player.context_skills(true).airborne, None);
        self.frame(true, None)?;
        assert_eq!(self.player.runtime.action.state, CharacterState::Jump);
        assert_eq!(self.player.runtime.action.jump_phase, JumpPhase::Preparing);
        for _ in 0..100 {
            assert_eq!(self.player.context_skills(true).airborne, None);
            self.frame(false, None)?;
            let a = &self.player.runtime.action;
            assert_eq!(a.state, CharacterState::Jump);
            if a.jump_phase == JumpPhase::Airborne {
                assert_eq!(a.jump_mode, JumpMode::Normal);
                return Ok(());
            }
        }
        anyhow::bail!("角色起跳动画未进入空中阶段")
    }
}

/// 4DD390 的沉默也阻止不消耗材料的技能。旧触点在限制期间不能穿过角色的复核。
#[test]
fn air_skill_silence_and_cost() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut b = Air::new(&a, 0, &[[16, 1]])?;
    b.jump()?;
    assert_eq!(b.player.context_skills(false).airborne, Some(16));
    assert!(
        b.player.runtime.skills.skills[&16]
            .data
            .consume_items
            .is_empty()
    );
    let mp = b.player.usage.mp.value;
    b.player.usage.mp.value = 0;
    assert_eq!(b.player.context_skills(true).airborne, None);
    b.player.usage.mp.value = mp;
    b.player.limit_control(&a, 30, b.now)?;
    assert_eq!(b.player.context_skills(false).airborne, None);
    assert!(b.frame(false, Some(16))?.is_none());
    assert_eq!(b.player.usage.mp.value, mp);
    b.frame(false, None)?;
    assert_eq!(b.player.context_skills(true).airborne, None);
    b.frame(false, None)?;
    assert_eq!(b.player.context_skills(true).airborne, Some(16));
    let now = b.now;
    b.player
        .runtime
        .skills
        .skills
        .get_mut(&16)
        .unwrap()
        .set_cool_time(100, now);
    assert_eq!(b.player.context_skills(true).airborne, None);
    Ok(())
}

/// 后跳与普通跳跃共用状态六，只有普通起跳才用空中技能替换跳跃按钮。
#[test]
fn air_skill_back_step() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut b = Air::new(&a, 0, &[[16, 1], [169, 1]])?;
    assert_eq!(b.player.context_skills(true).back_step, Some(169));
    b.frame(false, Some(169))?;
    let r = &b.player.runtime;
    assert_eq!(r.action.state, CharacterState::Jump);
    assert_eq!(r.action.jump_phase, JumpPhase::Airborne);
    assert_eq!(r.action.jump_mode, JumpMode::Alternate);
    assert!(r.skills.skills[&16].enabled_for_state);
    assert_eq!(b.player.context_skills(true).airborne, None);
    Ok(())
}

/// 72CFC0 中的 42 只开放 15 的空中入口，不能代替主动技能。74EBA9 在出手时生成 23008。
#[test]
fn air_skill_mage_launch() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    for skill in [15, 42] {
        let mut b = Air::new(&a, 3, &[[skill, 1]])?;
        b.jump()?;
        assert_eq!(b.player.context_skills(true).airborne, None);
    }
    let mut b = Air::new(&a, 3, &[[15, 1], [42, 1]])?;
    b.jump()?;
    assert_eq!(b.player.context_skills(false).airborne, Some(15));
    let before = b.player.usage.mp.value;
    let (state, args) = b.frame(false, Some(15))?.expect("空中施法请求");
    assert_eq!(state, CharacterState::Casting);
    assert_eq!(args[2], 15);
    assert_eq!(&args[11..], &[0, 1]);
    assert_eq!(b.player.runtime.action.state, CharacterState::Casting);
    assert!(b.player.usage.mp.value < before);
    assert_eq!(b.player.context_skills(true).airborne, None);
    for _ in 0..100 {
        b.frame(false, None)?;
        if b.player
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 23008)
        {
            return Ok(());
        }
    }
    anyhow::bail!("空中施放后未产生 23008")
}

/// 6DC730 的旋风腿独立读取格斗家允许表，不能从其他职业的技能号推测可施放性。
#[test]
fn air_skill_fighter_whirl() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut b = Air::new(&a, 1, &[[58, 1]])?;
    b.jump()?;
    assert_eq!(b.player.context_skills(true).airborne, Some(58));
    Ok(())
}
