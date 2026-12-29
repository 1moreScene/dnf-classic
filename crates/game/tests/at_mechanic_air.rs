//! 正式按键采样和角色入口一起验证 59、63、83 原指令与快捷栏的消耗和冷却。
use anyhow::Result;
use dnf_game::{
    character::{input::LogicalKey, state::CharacterState},
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use dnf_pvf::Archive;

/// 每次新建独立角色，从同一物品栏出发。指令样本保留原安装记录，只送方向键和技能键。
fn cast(a: &Archive, skill: u8, command: Option<[LogicalKey; 4]>) -> Result<(i32, i32)> {
    let mut p = PlayerCharacter::load_job(a, 5, [600., 300., 0.], 0, 0, 60, 3)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.objects.install_scene([0x111, 11], false, [].into());
    p.install_skills(a, &[[skill, 2]])?;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 8,
            ..Default::default()
        });
    let bindings = &p.skill_environment.bindings;
    let keys = if let Some(sequence) = command {
        sequence.map(|k| bindings.keys[&(k as i32)].key).to_vec()
    } else {
        p.runtime.skill_input.entries[0] = Some(skill.into());
        vec![bindings.shortcuts[0]]
    };
    p.update(0, &Default::default(), None)?;
    let mut input = BindingInputContext::default();
    let mut now = 20;
    let mp = p.usage.mp.value;
    for key in keys {
        for pressed in [true, false] {
            input.primary.set_key(key, pressed);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut input, &mut p.runtime, true);
            p.update(now, &held, None)?;
            p.apply_local_notifications()?;
            now += 20;
        }
    }
    if skill == 63 {
        assert_eq!(p.runtime.action.state, CharacterState::from_native(29));
    } else {
        assert_eq!(p.runtime.casting.map(|c| c.skill), Some(skill.into()));
    }
    let cooldown = p.runtime.skills.skills[&i32::from(skill)].remaining_cool_time(now - 20);
    Ok((mp - p.usage.mp.value, cooldown))
}

/// 指令顺序与本职脚本逐项对应，消耗和冷却均从角色运行结果读取。
#[test]
fn at_mechanic_air_command_and_key() -> Result<()> {
    use LogicalKey::{Down, Left, Right, Skill, Up};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (skill, sequence) in [
        (59, [Left, Down, Right, Skill]),
        (63, [Up, Down, Up, Skill]),
        (83, [Up, Down, Down, Skill]),
    ] {
        let key = cast(&a, skill, None)?;
        let command = cast(&a, skill, Some(sequence))?;
        eprintln!("女机械 {skill} 快捷栏 {key:?} 指令 {command:?}");
        assert!(command.0 > 0 && command.0 < key.0);
        assert!(command.1 > 0 && command.1 < key.1);
    }
    Ok(())
}
