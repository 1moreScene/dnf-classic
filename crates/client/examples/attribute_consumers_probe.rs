//! 角色属性消费者只读审计；数值刺激仅在隔离对象中，不修改角色资料或游戏 UI。
use anyhow::Result;
use dnf_client::game_ui::PlayerStatus;
use dnf_game::{
    character::{
        action_entry::ActionEntryRequest, attribute_record::AttributeRecord,
        attributes::CharacterAttributes, hp::initial_hp, movement_control::MovementEnvironment,
        state::CharacterState,
    },
    combat::mp::MpState,
    jobs::swordman::runtime::SwordmanCharacter,
};
use serde_json::json;

/// 捕获同一活动对象的实际运动倍率、动画输出与物理速度，供原完整辅助链逐步比较。
fn speed_snapshot(actor: &SwordmanCharacter) -> serde_json::Value {
    json!({"movement_rate":actor.runtime.movement.movement_rate,
        "animation_rate":actor.runtime.movement.animation_rate,
        "animation_bits":actor.runtime.resources.animation_percent.to_bits(),
        "velocity_bits":actor.runtime.physics.axes.map(|axis|axis.velocity.to_bits())})
}

/// 实际倍率安装、属性重算及逐帧刷新共用同一状态，不以孤立 getter 结果代替消费者接入。
fn speed_lifecycle(archive: &dnf_pvf::Archive) -> Result<Vec<serde_json::Value>> {
    let mut result = Vec::new();
    for (tag, source) in [
        ("[move speed]", 1),
        ("[attack speed]", 2),
        ("[attack speed]", 3),
        ("[cast speed]", 4),
    ] {
        for outer in [0.0_f32, 0.25, 1.0, 1.5] {
            let mut actor = SwordmanCharacter::load_initial(archive, [0.; 3], 0, 0)?;
            actor.runtime.attributes.set_base(tag, -7)?;
            actor.runtime.attributes.set_multiplier(tag, 1.0)?;
            actor.refresh_attributes()?;
            actor.runtime.resources.input_directions = [
                dnf_game::character::movement::MovementDirection::Right,
                dnf_game::character::movement::MovementDirection::Stopped,
            ];
            actor.runtime.movement.directions = actor.runtime.resources.input_directions;
            actor.runtime.movement.SetStaticSpeedInfo(
                [source; 2],
                [1000; 2],
                [outer; 2],
                &mut actor.runtime.physics,
                &mut actor.runtime.resources,
            )?;
            let mut trace = vec![speed_snapshot(&actor)];
            for base in [2001, 2001, -7] {
                actor.runtime.attributes.set_base(tag, base)?;
                actor
                    .runtime
                    .attributes
                    .set_multiplier(tag, if base == 2001 { 0.75 } else { 1.0 })?;
                actor.refresh_attributes()?;
                actor
                    .runtime
                    .movement
                    .refresh_rates(&mut actor.runtime.physics, &mut actor.runtime.resources)?;
                trace.push(speed_snapshot(&actor));
            }
            result.push(json!({"tag":tag,"source":source,"outer":outer,"trace":trace}));
        }
    }
    Ok(result)
}

/// 输出当前生产 getter、状态入口及个人信息值，不用测试公式替代生产消费者。
fn main() -> Result<()> {
    let archive =
        dnf_pvf::Archive::open("dnf-client/Script.pvf", &dnf_pvf::KeyMaterial::default())?;
    let (_, document) = dnf_pvf::character::Document::for_job(&archive, 0)?;
    let mut actor = SwordmanCharacter::load_initial(&archive, [0.; 3], 0, 0)?;
    let mut speeds = Vec::new();
    for (tag, source) in [
        ("[move speed]", 1),
        ("[attack speed]", 2),
        ("[attack speed]", 3),
        ("[cast speed]", 4),
    ] {
        for base in [-2000, -1, 0, 1, 2, 850, 16777217] {
            for multiplier in [1.0_f32, 0.25, -1.0] {
                actor.runtime.attributes.set_base(tag, base)?;
                actor.runtime.attributes.set_multiplier(tag, multiplier)?;
                actor.refresh_attributes()?;
                speeds.push(json!({"tag":tag,"source":source,"base":base,"multiplier":multiplier,
                    "raw":actor.runtime.attributes.integer(tag)?,"consumed":actor.runtime.resources.rate_for_source(source)}));
            }
        }
        actor.runtime.attributes.set_base(tag, 1000)?;
        actor.runtime.attributes.set_multiplier(tag, 1.0)?;
    }
    let casting = actor.runtime.enter_common_action(ActionEntryRequest {
        state: CharacterState::Casting,
        arguments: Vec::new(),
        reset_state_timer: true,
        reset_body_motion: true,
    });
    let casting =
        json!({"accepted":casting.is_ok(),"error":casting.err().map(|error|error.to_string())});
    let record = AttributeRecord::for_level(&document, 1, 0)?;
    let stamina:Vec<_>=[0,99,100,101].into_iter().map(|value| {
        let result=CharacterAttributes::from_wire(&document,1,0,&record.wire(value));
        json!({"stamina":value,"accepted":result.is_ok(),"error":result.err().map(|error|error.to_string())})
    }).collect();
    let attributes = CharacterAttributes::from_initial(&document)?;
    let hp = initial_hp(&attributes)?;
    let mp = MpState::initialized(attributes.integer("[mp max]")?);
    let rules = dnf_game::combat::damage::DamageRules::load(&archive)?;
    let status = PlayerStatus {
        poisoned: false,
        actor_id: 1,
        rules: &rules,
        hp: &hp,
        mp: &mp,
        attributes: &attributes,
    };
    let personal: Result<Vec<_>> = (0..30)
        .map(|index| Ok(json!({"index":index,"value":status.personal_value(index)?})))
        .collect();
    println!(
        "{}",
        json!({"speeds":speeds,"speed_lifecycle":speed_lifecycle(&archive)?,"casting":casting,"stamina":stamina,"personal":personal?})
    );
    Ok(())
}
