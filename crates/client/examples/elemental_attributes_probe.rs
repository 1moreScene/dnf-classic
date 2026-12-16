//! Python 元素强化与抗性全链路探针：真实会话、属性面板、ATK、控制端伤害及 HP 通知。
use anyhow::{Context, Result};
use dnf_client::{active_character::ActiveCharacter, game_ui::PlayerStatus};
use dnf_game::{
    attack::AttackInfo,
    character::{
        action_entry::ActionEntryEnvironment, attribute_record::AttributeRecord,
        attributes::CharacterAttributes, motion_player::AttackSelection,
    },
    combat::{
        character_damage::character_counter_attack,
        character_hit::receive_initial_character_hit,
        damage::{
            AttackerDamageProperties, DamageCalculationInput, DamageEvent, DamageRules,
            DefenderDamageProperties,
        },
    },
    random::next_time_random,
};
use dnf_protocol::{
    Character,
    peer::{self, HitPacket},
    player::{CharacterDetails, CharacterStats},
};
use dnf_pvf::{
    Archive,
    attack::AttackDocument,
    character::{ATTRIBUTE_TAGS, Document},
    equipment::{Catalog, Equipment},
};
use serde_json::{Value, json};
use std::{io::BufRead, sync::Arc};

/// 用真实 CHR 成长记录构造网络基础资料；编号只属于这个进程内的隔离场景。
fn details(
    archive: &Archive,
    job: u8,
    level: u8,
    actor_id: u16,
) -> Result<(Character, CharacterDetails)> {
    let (_, document) = Document::for_job(archive, job)?;
    Ok((
        Character {
            slot: 0,
            name: String::new(),
            job,
            growth: 0,
            level,
            pvp_grade: 0,
            appearance: vec![],
        },
        CharacterDetails {
            actor_id,
            experience: 0,
            stats: CharacterStats::new(
                AttributeRecord::for_level(&document, level.try_into()?, 0)?.wire(100),
            )?,
            equipment: vec![],
            skills: vec![],
            creature_level: 0,
            extensions: [0; 3],
        },
    ))
}

/// 极端值只作为显式测试输入进入同一个公共属性存储，不改写 PVF、账号或界面文本。
fn overrides(attributes: &mut CharacterAttributes, values: &Value) -> Result<()> {
    for (index, &tag) in ATTRIBUTE_TAGS[6..10].iter().enumerate() {
        if let Some(value) = values["resistance"][index].as_i64() {
            attributes.set_base(tag, value.try_into()?)?;
        }
        if let Some(value) = values["resistance_rates"][index].as_f64() {
            attributes.set_multiplier(tag, value as f32)?;
        }
        if let Some(value) = values["reinforcement"][index].as_i64() {
            attributes.elemental_damage[index].base = value.try_into()?;
        }
        if let Some(value) = values["attack_rates"][index].as_f64() {
            attributes.elemental_damage[index].multiplier = value as f32;
        }
    }
    Ok(())
}

/// 面板、封送和原值一起输出，检查显示顺序没有反过来改变战斗属性顺序。
fn projection(actor: &ActiveCharacter, rules: &DamageRules) -> Result<Value> {
    let player = &actor.player;
    let status = PlayerStatus {
        poisoned: player
            .runtime
            .has_active_status(dnf_game::character::active_status::ActiveStatus::Poison),
        actor_id: actor.actor_id,
        attributes: &player.runtime.attributes,
        hp: &player.runtime.hp,
        mp: &player.usage.mp,
        rules,
    };
    Ok(json!({"attributes": player.runtime.attributes,
        "panel": (22..30).map(|index| status.personal_value(index)).collect::<Result<Vec<_>>>()?}))
}

/// 一行输入复用两个活动角色；临时声明仅替换本进程注册表，处理后恢复原注册项。
fn main() -> Result<()> {
    let archive =
        Archive::from_bytes(std::fs::read("dnf-client/Script.pvf")?, &Default::default())?;
    let rules = DamageRules::load(&archive)?;
    let mut catalog = Arc::new(Catalog::load(&archive)?);
    for line in std::io::stdin().lock().lines() {
        let input: Value = serde_json::from_str(&line?)?;
        if input["dispatch"].as_bool().unwrap_or(false) {
            let (_, doc) = Document::for_job(&archive, 0)?;
            let mut source = CharacterAttributes::from_initial(&doc)?;
            let mut target = source.clone();
            overrides(&mut source, &input["source"])?;
            overrides(&mut target, &input["target"])?;
            let attack = AttackInfo {
                elemental_properties: serde_json::from_value(input["elements"].clone())?,
                ..Default::default()
            };
            let defender =
                DefenderDamageProperties::against_character(&source, &target, &attack, 0x111, 1)?;
            println!("{}", json!({"resistance": defender.elemental_resistance}));
            continue;
        }
        let mut replaced = Vec::new();
        if let Some(fixtures) = input["fixtures"].as_array() {
            let catalog =
                Arc::get_mut(&mut catalog).context("fixture catalog is still borrowed")?;
            for fixture in fixtures {
                let id = fixture["id"].as_u64().context("fixture id")?.try_into()?;
                let equipment = Equipment::parse(
                    format!("equipment/fixture/{id}.equ"),
                    fixture["script"]
                        .as_str()
                        .context("fixture EQU")?
                        .as_bytes(),
                )?;
                replaced.push((id, catalog.0.insert(id, equipment)));
            }
        }
        let job = input["job"].as_u64().unwrap_or(0).try_into()?;
        let level = input["level"].as_u64().unwrap_or(60).try_into()?;
        let target_job = input["target_job"].as_u64().unwrap_or(0).try_into()?;
        let (character, mut source_details) = details(&archive, job, level, 9)?;
        let (target_character, mut target_details) = details(&archive, target_job, level, 10)?;
        let mut actor =
            ActiveCharacter::enter(catalog.clone(), &archive, &character, &source_details, 0)?;
        let mut target = ActiveCharacter::enter(
            catalog.clone(),
            &archive,
            &target_character,
            &target_details,
            0,
        )?;
        let mut results = Vec::new();
        let mut now = 0;
        for step in input["steps"].as_array().context("elemental steps")? {
            source_details.equipment = serde_json::from_value(step["equipment"].clone())?;
            target_details.equipment = serde_json::from_value(step["target_equipment"].clone())?;
            actor.install_details(&archive, &character, &source_details, true)?;
            target.install_details(&archive, &target_character, &target_details, true)?;
            overrides(&mut actor.player.runtime.attributes, &step["source"])?;
            overrides(&mut target.player.runtime.attributes, &step["target"])?;
            let source_projection = projection(&actor, &rules)?;
            let target_projection = projection(&target, &rules)?;
            if input["attributes_only"].as_bool().unwrap_or(false) {
                results.push(json!({"source": source_projection, "target": target_projection}));
                continue;
            }
            if let Some(script) = step["attack_script"].as_str() {
                let attack = AttackInfo::from_document(&AttackDocument::parse(script.as_bytes())?)?;
                actor.player.runtime.resources.install_attack(Some(&attack));
            } else {
                let handle = actor
                    .player
                    .runtime
                    .resources
                    .load_attack(&archive, AttackSelection::Normal(0))?;
                actor.player.runtime.resources.install_attack_info(handle)?;
            }
            let attack = actor.player.runtime.resources.motions.attack.clone();
            target.player.runtime.controlling = step["controlling"].as_bool().unwrap_or(true);
            target.player.runtime.damage.clock = || 0;
            // 伤害和同步断言使用相同满血起点，恢复值显式置零，避免其它已验证机制干扰边界。
            let hp = target.player.runtime.attributes.integer("[hp max]")?;
            target.player.runtime.hp.dead = false;
            target.player.runtime.assign_hp(hp, true);
            target.player.runtime.hp_outputs.clear();
            target
                .player
                .runtime
                .attributes
                .set_base("[hp regen speed]", 0)?;
            target
                .player
                .runtime
                .attributes
                .set_base("[mp regen speed]", 0)?;
            let mut remote = ActiveCharacter::enter(
                catalog.clone(),
                &archive,
                &target_character,
                &target_details,
                now,
            )?;
            remote.player.runtime.controlling = false;
            let mut random = *target.player.runtime.damage.random.borrow();
            next_time_random(None, &mut random, &mut || 0);
            let seed = next_time_random(None, &mut random, &mut || 0);
            let direction = actor
                .player
                .runtime
                .hit_direction_to(&target.player.runtime);
            let damage_input = DamageCalculationInput {
                attack: attack.clone(),
                attacker: AttackerDamageProperties::initial_character(
                    &actor.player.runtime.attributes,
                    actor.player.runtime.queue.object_flags,
                    actor.player.runtime.level,
                )?,
                defender: DefenderDamageProperties::against_character(
                    &actor.player.runtime.attributes,
                    &target.player.runtime.attributes,
                    &attack,
                    target.player.runtime.queue.object_flags,
                    target.player.runtime.level,
                )?,
                event: DamageEvent::initial_character(
                    seed,
                    100,
                    direction != target.player.runtime.resources.facing,
                    character_counter_attack(&attack, target.player.runtime.action.state),
                ),
                rules: rules.clone(),
            };
            let packet = HitPacket {
                attacker: [0x111, 9],
                target: [0x111, 10],
                contact_x_bits: 0,
                contact_remaining: [0; 5],
                random_seed: 0,
                stuck: step["stuck"].as_bool().unwrap_or(false),
            };
            let body = packet.encode_body();
            let result = receive_initial_character_hit(
                &HitPacket::decode_body(&body)?,
                &mut actor.player,
                &mut target.player,
                &rules,
            )?;
            let after = target.player.runtime.hp.value;
            let mut messages = target.drain_notifications();
            let immediate = messages.len();
            now += 1000;
            target.player.runtime.update_status(
                now,
                &mut target.player.usage.mp,
                &mut target.player.skill_environment,
            )?;
            let at_boundary = target.drain_notifications();
            let boundary_count = at_boundary.len();
            messages.extend(at_boundary);
            now += 1;
            target.player.runtime.update_status(
                now,
                &mut target.player.usage.mp,
                &mut target.player.skill_environment,
            )?;
            messages.extend(target.drain_notifications());
            let mut wire = Vec::new();
            for message in messages {
                let accepted = remote.receive(message.opcode, &message.body)?;
                wire.push(
                    json!({"opcode": message.opcode, "body": message.body, "accepted": accepted}),
                );
            }
            let returned = remote.drain_notifications().len();
            results.push(json!({"source": source_projection, "target": target_projection,
                "input": damage_input, "received": result.received, "damage": result.damage,
                "hp_before": hp, "hp_after": after, "immediate": immediate, "boundary": boundary_count,
                "wire": wire, "remote_hp": remote.player.runtime.hp.value, "returned": returned,
                "hp_opcode": peer::SET_HP}));
        }
        drop(actor);
        drop(target);
        let catalog = Arc::get_mut(&mut catalog).context("fixture catalog was retained")?;
        for (id, equipment) in replaced {
            if let Some(equipment) = equipment {
                catalog.0.insert(id, equipment);
            } else {
                catalog.0.remove(&id);
            }
        }
        println!("{}", json!(results));
    }
    Ok(())
}
