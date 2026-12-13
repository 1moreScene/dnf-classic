//! 角色自身属性、成长与派生消费者的 Python 验证入口；不创建窗口或读取测试属性表。
use anyhow::Result;
use dnf_game::{
    character::attributes::CharacterAttributes,
    combat::{
        attack_power::AttackPowerContext,
        damage::{
            AttackerDamageProperties, DamageCalculationInput, DamageEvent, DamageRules,
            DefenderDamageProperties,
        },
    },
    jobs::swordman::runtime::SwordmanCharacter,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, Read},
};

#[derive(Deserialize)]
struct Source {
    path: String,
    level: i8,
    grow_type: u8,
}
#[derive(Deserialize)]
struct ScriptSource {
    script: String,
    level: i8,
    grow_type: u8,
}
#[derive(Deserialize)]
struct Consumer {
    source: Source,
    overrides: BTreeMap<String, i32>,
}
#[derive(Default, Deserialize)]
struct Input {
    #[serde(default)]
    sources: Vec<Source>,
    #[serde(default)]
    scripts: Vec<ScriptSource>,
    #[serde(default)]
    powers: Vec<AttackPowerContext>,
    #[serde(default)]
    consumers: Vec<Consumer>,
    #[serde(default)]
    runtime: bool,
}

/// 真实活动对象属性重算后采样，确保动作、HP/MP 与伤害封送没有读取旧副本。
fn runtime_snapshot(actor: &SwordmanCharacter) -> Result<Value> {
    let r = &actor.runtime;
    Ok(
        json!({"attributes":r.attributes,"level":r.level,"hp":r.hp,"mp":actor.usage.mp,
        "maximum_mp":actor.skill_environment.maximum_mp,"move_speed":r.resources.attributes.movement_speed,
        "attack_speed":r.resources.attributes.attack_speed,"jump_power":r.resources.attributes.jump_power,
        "cast_speed":r.resources.attributes.cast_speed,"weight":r.resources.attributes.weight,"recovery":r.damage.recovery,
        "attacker":AttackerDamageProperties::initial_character(&r.attributes,r.queue.object_flags,r.level)?,
        "defender":DefenderDamageProperties::initial_character(&r.attributes,r.queue.object_flags,r.level)?}),
    )
}

/// 对比数据使用完整 PVF；返回生产封送的伤害输入，交给现有原完整伤害链参考执行。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let input: Input = serde_json::from_str(&raw)?;
    let archive =
        dnf_pvf::Archive::open("dnf-client/Script.pvf", &dnf_pvf::KeyMaterial::default())?;
    let sources = input
        .sources
        .iter()
        .map(|s| CharacterAttributes::load_level(&archive, &s.path, s.level, s.grow_type))
        .collect::<Result<Vec<_>>>()?;
    let scripts = input
        .scripts
        .iter()
        .map(|s| {
            CharacterAttributes::from_level(
                &dnf_pvf::character::Document::parse(s.script.as_bytes())?,
                s.level,
                s.grow_type,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let mut consumers = Vec::new();
    let rules = DamageRules::load(&archive)?;
    for c in input.consumers {
        let s = c.source;
        let mut attributes =
            CharacterAttributes::load_level(&archive, &s.path, s.level, s.grow_type)?;
        for (tag, base) in c.overrides {
            attributes.set_base(&tag, base)?;
        }
        let attacker = AttackerDamageProperties::initial_character(&attributes, 0x11, s.level)?;
        let defender = DefenderDamageProperties::initial_character(&attributes, 0x11, s.level)?;
        let mut damages = Vec::new();
        for attack_type in [0, 1, 2] {
            let attack = dnf_game::attack::AttackInfo {
                damage: 100.,
                attack_type,
                ..Default::default()
            };
            damages.push(DamageCalculationInput {
                attack,
                attacker: attacker.clone(),
                defender: defender.clone(),
                event: DamageEvent::initial_character(1234, 100, false, false),
                rules: rules.clone(),
            });
        }
        consumers.push(json!({"attack_power":[attributes.normal_attack_power(0,0,&rules)?,attributes.normal_attack_power(1,0,&rules)?],"attributes":attributes,"attacker":attacker,"defender":defender,"damage_inputs":damages}));
    }
    let mut runtime = Vec::new();
    if input.runtime {
        let mut actor = SwordmanCharacter::load_initial(&archive, [0.; 3], 0, 0)?;
        actor.runtime.assign_hp(93, false);
        runtime.push(runtime_snapshot(&actor)?);
        actor.recalculate_attributes(&archive, 60, 1)?;
        runtime.push(runtime_snapshot(&actor)?);
        actor
            .runtime
            .attributes
            .set_base("[physical attack]", 999)?;
        actor
            .runtime
            .attributes
            .set_base("[physical defense]", 888)?;
        actor.runtime.attributes.set_base("[magical attack]", 777)?;
        actor
            .runtime
            .attributes
            .set_base("[magical defense]", 666)?;
        actor.runtime.attributes.set_base("[move speed]", 1200)?;
        actor.refresh_attributes()?;
        runtime.push(runtime_snapshot(&actor)?);
        actor.recalculate_attributes(&archive, 1, 0)?;
        runtime.push(runtime_snapshot(&actor)?);
        actor = SwordmanCharacter::load_level(&archive, [0.; 3], 0, 0, 60, 1)?;
        runtime.push(runtime_snapshot(&actor)?);
    }
    println!(
        "{}",
        json!({"sources":sources,"scripts":scripts,"powers":input.powers.iter().map(AttackPowerContext::resolve).collect::<Vec<_>>(),"consumers":consumers,"runtime":runtime})
    );
    Ok(())
}
