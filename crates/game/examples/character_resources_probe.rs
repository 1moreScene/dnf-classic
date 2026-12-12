//! 从独立 Python PVF 夹具检查实际资源池，不用动作表长度代替攻击资料声明。
use anyhow::{Context, Result};
use dnf_game::{
    character::{
        action_entry::{ActionEntryEnvironment, ActionMotion},
        motion_player::AttackSelection,
        runtime_resources::{CharacterResources, RuntimeAttributes},
    },
    jobs::JumpFrames,
    physics::GravityParameters,
};
use dnf_pvf::{Archive, KeyMaterial};
use serde_json::json;

/// 只装载生产资源并查询原下标，零属性不会进入动作或数值计算。
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let archive = Archive::open(
        args.get(1).context("PVF path missing")?,
        &KeyMaterial::default(),
    )?;
    let mut resources = CharacterResources::load(
        &archive,
        "character/swordman/swordman.chr",
        RuntimeAttributes {
            movement_speed: 0,
            attack_speed: 0,
            jump_attack_speed: 0,
            cast_speed: 0,
            jump_speed: 0,
            jump_power: 0,
            weight: 0,
            gravity: GravityParameters {
                base_gravity: 0,
                actor_adjustment: 0,
                map_adjustment: None,
                jump_speed: 0,
                jump_speed_multiplier: 1.,
            },
            axis_modifiers: [1.; 2],
        },
        JumpFrames {
            start: 0,
            fall: 0,
            landing: 0,
        },
        0,
        0,
    )?;
    let mut output = Vec::new();
    for index in 0..args.get(2).context("query count missing")?.parse::<i32>()? {
        let handle = if args.get(3).is_some_and(|kind| kind == "extra") {
            resources.load_attack(&archive, AttackSelection::Extra(usize::try_from(index)?))?
        } else {
            resources.attack_info(ActionMotion::NormalAttack, index)
        };
        // 与原公共状态八一致：没有资料句柄时不安装，空槽必须由装载器提供真正默认资料。
        if handle.is_some() {
            resources.install_attack_info(handle)?;
        }
        output.push(json!({"index":index,"loaded":handle.is_some(),"damage":resources.motions.attack.damage}));
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
