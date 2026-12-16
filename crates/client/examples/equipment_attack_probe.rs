//! Python 装备攻击回归：调用正式会话穿脱、ATK 安装及控制端受击，不创建窗口。
use anyhow::{Context, Result};
use dnf_client::active_character::ActiveCharacter;
use dnf_game::{
    attack::AttackInfo,
    character::{
        action_entry::ActionEntryEnvironment, attribute_record::AttributeRecord,
        equipment_attack::EquipmentAttackAbility, motion_player::AttackSelection,
    },
    combat::{character_hit::receive_initial_character_hit, damage::DamageRules},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::{
    Character,
    peer::HitPacket,
    player::{CharacterDetails, CharacterStats},
};
use dnf_pvf::{Archive, attack::AttackDocument, equipment::Catalog};
use serde_json::{Value, json};
use std::{io::BufRead, sync::Arc};

/// 同一行的多个快照复用活动角色；每次攻击从资源副本安装，随后经真实受击入口扣血。
fn main() -> Result<()> {
    let archive =
        Archive::from_bytes(std::fs::read("dnf-client/Script.pvf")?, &Default::default())?;
    let catalog = Arc::new(Catalog::load(&archive)?);
    let rules = DamageRules::load(&archive)?;
    for line in std::io::stdin().lock().lines() {
        let input: Value = serde_json::from_str(&line?)?;
        if let Some(sources) = input["sources"].as_array() {
            let mut attack = AttackInfo::from_document(&AttackDocument::parse(
                input["script"].as_str().context("ATK script")?.as_bytes(),
            )?)?;
            for source in sources {
                let ability: EquipmentAttackAbility = serde_json::from_value(source.clone())?;
                ability.install(&mut attack);
            }
            println!("{}", serde_json::to_string(&attack)?);
            continue;
        }
        let job = input["job"].as_u64().unwrap_or(0).try_into()?;
        let level = input["level"].as_u64().unwrap_or(60).try_into()?;
        let character = Character {
            slot: 0,
            name: String::new(),
            job,
            growth: 0,
            level,
            pvp_grade: 0,
            appearance: vec![],
        };
        let (_, document) = dnf_pvf::character::Document::for_job(&archive, job)?;
        let mut details = CharacterDetails {
            actor_id: 9,
            experience: 0,
            stats: CharacterStats::new(
                AttributeRecord::for_level(&document, level.try_into()?, 0)?.wire(100),
            )?,
            equipment: vec![],
            skills: vec![],
            creature_level: 0,
            extensions: [0; 3],
        };
        let mut actor = ActiveCharacter::enter(catalog.clone(), &archive, &character, &details, 0)?;
        let mut results = Vec::new();
        for step in input["steps"].as_array().context("equipment steps")? {
            details.equipment = serde_json::from_value(step["equipment"].clone())?;
            actor.install_details(&archive, &character, &details, true)?;
            let mut attacks = Vec::new();
            let mut base_attacks = Vec::new();
            for selection in [
                AttackSelection::Normal(0),
                AttackSelection::Jump,
                AttackSelection::Extra(0),
            ] {
                base_attacks.push(
                    actor
                        .player
                        .runtime
                        .resources
                        .motions
                        .attack_resource(&archive, selection)?
                        .cloned()
                        .unwrap_or_default(),
                );
                let handle = actor
                    .player
                    .runtime
                    .resources
                    .load_attack(&archive, selection)?;
                for _ in 0..2 {
                    actor.player.runtime.resources.install_attack_info(handle)?;
                    attacks.push(actor.player.runtime.resources.motions.attack.clone());
                }
            }
            // 再装普攻，既有命中、伤害、HP 请求和协议编码消费者都读取这一实际副本。
            let handle = actor
                .player
                .runtime
                .resources
                .load_attack(&archive, AttackSelection::Normal(0))?;
            actor.player.runtime.resources.install_attack_info(handle)?;
            let mut target =
                PlayerCharacter::load_job(&archive, 0, [0.; 3], 2, 0, level.try_into()?, 0)?;
            target.runtime.network_identity = Some([0x111, 10]);
            target.runtime.controlling = step["controlling"].as_bool().unwrap_or(true);
            target.runtime.damage.clock = || 0;
            for (index, tag) in [
                "[fire resistance]",
                "[water resistance]",
                "[dark resistance]",
                "[light resistance]",
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(value) = input["resistance"][index].as_i64() {
                    target.runtime.attributes.set_base(tag, value.try_into()?)?;
                }
            }
            let packet = HitPacket {
                attacker: [0x111, 9],
                target: [0x111, 10],
                contact_x_bits: 0,
                contact_remaining: [0; 5],
                random_seed: 0,
                stuck: false,
            };
            let before = target.runtime.hp.value;
            let body = packet.encode_body();
            let packet = HitPacket::decode_body(&body)?;
            let hit =
                receive_initial_character_hit(&packet, &mut actor.player, &mut target, &rules)?;
            results.push(json!({
                "attacks": attacks,
                "base_attacks": base_attacks,
                "sources": actor.player.runtime.resources.equipment_attacks,
                "received": hit.received,
                "damage": hit.damage.map(|d| d.damage),
                "hp_before": before,
                "hp_after": target.runtime.hp.value,
                "hp_outputs": target.runtime.hp_outputs.len(),
            }));
        }
        println!("{}", json!(results));
    }
    Ok(())
}
