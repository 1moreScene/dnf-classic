//! 真实 STK、装备实例和两端 2D 回放。
use super::*;
use crate::character::equipment::EquipmentRules;

/// 构造独立的、无强化的装备实例，保留零品质种子。
fn worn(id: u32, slot: u8) -> EquippedItem {
    EquippedItem {
        slot,
        id,
        additional: 0,
        attribute: 0,
        durability: 1,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    }
}

/// 用全部卡片逐部位安装和卸下，必经实际品质、攻击、属性及技能资料入口。
#[test]
fn equipment_enchant_cards() -> Result<()> {
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let table = &catalog.1.enchanter;
    assert_eq!(
        (table.cards.len(), table.recipes.len(), table.items.len()),
        (97, 128, 95)
    );
    assert_eq!(
        table
            .recipes
            .keys()
            .filter(|k| table.items.contains_key(k))
            .count(),
        90
    );
    assert_eq!(
        (table.rank(224), table.rank(225), table.rank(1575)),
        (1, 2, 7)
    );
    assert_eq!(table.rate(2600221, 0)?[1], 70);
    assert_eq!(table.rate(2600221, 225)?[1], 100);
    assert!(!table.can_learn(5800, 0));
    assert!(!table.can_learn(2600245, 0));
    let mut player = crate::jobs::player::PlayerCharacter::load_job(&pvf, 0, [0.; 3], 0, 0, 60, 0)?;
    let attributes = &mut player.runtime.attributes;
    for (&id, card) in &table.cards {
        for slot in 9..19 {
            if !card.slots.contains(&slot) {
                assert!(table.resolve(slot, id).is_err());
                continue;
            }
            let (&base, equ) = catalog
                .0
                .iter()
                .find(|(_, e)| e.slot == slot && e.check_job(0).is_ok())
                .unwrap();
            let mut item = worn(base, slot);
            let collect =
                |i: &EquippedItem| rules.collect(&pvf, &catalog, 0, std::slice::from_ref(i));
            let plain = collect(&item)?;
            item.enchant = id;
            let bonuses = collect(&item)?;
            assert_eq!(bonuses.attacks.len(), plain.attacks.len() + 1);
            assert_eq!(
                bonuses.common.skills.len(),
                plain.common.skills.len() + card.ability.skill_levelup.len()
            );
            let mut attack = crate::attack::AttackInfo {
                weapon_damage_apply: true,
                ..Default::default()
            };
            bonuses.attacks.last().unwrap().install(&mut attack);
            if let Some(e) = card.ability.elemental_property {
                assert!(attack.elemental_properties.contains(&e));
            }
            if id == 3629 {
                assert_eq!(attack.stuck, -0.3);
            }
            let mut a = attributes.clone();
            let mut b = attributes.clone();
            plain.apply(&mut a)?;
            bonuses.apply(&mut b)?;
            if id == 3644 {
                assert_eq!(
                    b.weapon_attack[0].integer() - a.weapon_attack[0].integer(),
                    5
                );
            }
            item.durability = 0;
            let broken = collect(&item)?;
            item.enchant = 0;
            assert_eq!(
                broken.attacks.len(),
                collect(&item)?.attacks.len() + usize::from(equ.usable(0))
            );
            item.durability = 1;
            assert_eq!(collect(&item)?.attacks.len(), plain.attacks.len());
        }
    }
    assert!(table.resolve(9, u32::MAX).is_err());
    Ok(())
}

/// 按真实 S 孔触发全部六枚，验证概率、孔号、重复快照、效果时长和冷却。
#[test]
fn equipment_enchant_jewels() -> Result<()> {
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let catalog = Catalog::load_runtime(&pvf)?;
    let seed = (0..1_000_000)
        .find(|&s| probability_draw(s, 0) == 0)
        .unwrap();
    let mut item = worn(40681, 3);
    item.durability = 0;
    let plan = catalog
        .get(item.id)?
        .avatar
        .as_ref()
        .unwrap()
        .socket_plans()?
        .into_iter()
        .find(|v| v[0] == 16)
        .unwrap();
    let actor = AuraActor {
        identity: [0x111, 1],
        position: [0; 3],
        team: 0,
        excluded: false,
    };
    let mut player = crate::jobs::player::PlayerCharacter::load_job(&pvf, 0, [0.; 3], 0, 0, 60, 0)?;
    player.runtime.network_identity = Some(actor.identity);
    player.runtime.controlling = true;
    let mut count = 0;
    for (&id, jewel) in &catalog.1.jewels {
        if jewel.enchant.conditions.is_empty() {
            continue;
        }
        count += 1;
        item.avatar_sockets = plan
            .iter()
            .enumerate()
            .flat_map(|(i, mask)| {
                mask.to_le_bytes()
                    .into_iter()
                    .chain((if i == 0 { id } else { 0u32 }).to_le_bytes())
            })
            .collect();
        let sources = EffectSource::collect(&catalog, std::slice::from_ref(&item), &[])?;
        let mut state = EquipmentEffects::default();
        state.enter(seed, 0, &sources);
        let event = if id < 2540099 {
            EquipmentEvent::AttackSuccess
        } else {
            EquipmentEvent::UseSkill {
                job: 0,
                id: 46,
                casting: true,
            }
        };
        let ctx = EventContext {
            mode: 3,
            target: Some([0x211, 1]),
            ..Default::default()
        };
        let trigger = |s: &mut EquipmentEffects, now| {
            s.trigger(actor.identity, event, &ctx, now, &mut BTreeMap::new())
        };
        let list = trigger(&mut state, 100)?;
        assert_eq!(list.len(), 1, "{id}");
        let packet = EquipmentEffectPacket::decode_body(&list[0].packet.message()?.body)?;
        assert_eq!((packet.source, packet.slot, packet.condition), (3, 3, 0));
        let mut peer = EquipmentEffects::default();
        peer.enter(seed, 0, &sources);
        let restored = peer.receive(packet.clone(), 3)?.unwrap();
        assert_eq!(peer.random_index, 0);
        let mut delivered = 0;
        for (effect, duration) in restored.timed_effects() {
            match effect {
                Effect::Stat(change) => {
                    delivered += 1;
                    let tag = match id {
                        2540096 => "[attack speed]",
                        2540099 => "[cast speed]",
                        2540098 | 2540101 => "[move speed]",
                        _ => panic!("unexpected speed jewel {id}"),
                    };
                    let mut projection = StatusProjection::default();
                    let mut stats = player.runtime.attributes.clone();
                    let before = stats.action_speed(tag)?;
                    assert_eq!((change.value, duration), (50., 20000));
                    peer.apply_change(effect, duration, 100);
                    peer.advance(20099, actor, &[]);
                    assert_eq!(peer.changes.len(), 1);
                    projection.sync(&mut stats, vec![peer.changes[0].0.clone()])?;
                    assert!(stats.action_speed(tag)? > before);
                    peer.advance(20100, actor, &[]);
                    assert!(peer.changes.is_empty());
                    projection.sync(&mut stats, vec![])?;
                    assert_eq!(stats.action_speed(tag)?, before);
                }
                Effect::Restore(stat, unit, amount, ms) => {
                    delivered += 1;
                    assert_eq!((*amount, *ms), (200, 5000));
                    player.runtime.hp.value = 1;
                    player.usage.mp.value = 1;
                    peer.restore(stat, unit, *amount, *ms, 100, &player)?;
                    for (now, expected) in [(2600, 101), (5100, 201), (6100, 201)] {
                        peer.advance_restores(&mut player, now)?;
                        let values = (player.runtime.hp.value, player.usage.mp.value);
                        assert_eq!(
                            values,
                            if id == 2540097 {
                                (expected, 1)
                            } else {
                                (1, expected)
                            }
                        );
                    }
                }
                _ => {}
            }
        }
        assert_eq!(delivered, 1);
        let mut missed = EquipmentEffects::default();
        let limit = if id < 2540099 { 100 } else { 200 };
        let miss_seed = (0..1_000_000)
            .find(|&s| probability_draw(s, 0) == limit)
            .unwrap();
        missed.enter(miss_seed, 0, &sources);
        assert!(trigger(&mut missed, 100)?.is_empty());
        assert_eq!(missed.random_index, 1);
        let last_hit = (0..1_000_000)
            .find(|&s| probability_draw(s, 0) == limit - 1)
            .unwrap();
        missed.enter(last_hit, 0, &sources);
        assert_eq!(trigger(&mut missed, 100)?.len(), 1);
        state.install(&sources);
        let index = state.random_index;
        assert!(trigger(&mut state, 30099)?.is_empty());
        assert_eq!(state.random_index, index);
        trigger(&mut state, 30100)?;
        assert_eq!(state.random_index, index + 1);
        let mut wrong = packet.clone();
        wrong.source = 4;
        assert!(peer.receive(wrong, 3)?.is_none());
        let mut replacement = sources.clone();
        let replacement_id = if id == 2540096 { 2540098 } else { 2540096 };
        let marker = replacement
            .iter_mut()
            .find(|s| s.enchant.is_some())
            .unwrap();
        marker.enchant = Some(EnchantSource::Socket {
            index: 0,
            jewel: replacement_id,
        });
        marker.conditions = catalog.1.jewels[&replacement_id].enchant.conditions.clone();
        peer.install(&replacement);
        assert!(!peer.still_equipped(&list[0]));
        peer.install(&[]);
        assert!(peer.receive(packet, 3)?.is_none());
        assert!(!peer.still_equipped(&list[0]));
    }
    assert_eq!(count, 6);
    Ok(())
}
