//! 背包提交前的职业状态判断，使用实际 EQU 和编号词条。
use super::*;
use crate::{
    font::Font,
    scene::{ControlId, Scene},
};
use dnf_game::{
    character::{equipment::EquipmentCoolTimes, state::CharacterState},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::{
    inventory::Item,
    player::{CharacterDetails, CharacterStats, CurrentCharacterInfo, EquippedItem},
};
use std::path::Path;

/// 488A20 先处理资格、解封和部位冷却。动作受限只提示，不得提交穿脱或播放冷却失败音。
#[test]
fn gunner_switch_inventory() -> Result<()> {
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    let mut scene = Scene::from_document(
        "test",
        dnf_pvf::ui::Document {
            encoding: "UTF-8",
            controls: vec![],
        },
        &mut assets,
    )?;
    let bag = ItemAddress {
        space: 0,
        slot: 3,
        id: 31301,
    };
    let worn = ItemAddress {
        space: 3,
        slot: 9,
        id: 31000,
    };
    let empty = ItemAddress {
        space: 0,
        slot: EQUIPMENT_SLOTS.start,
        id: 0,
    };
    for job in [2, 5] {
        let mut player = PlayerCharacter::load_job(&assets.pvf, job, [0.; 3], 0, 0, 60, 4)?;
        let mut ui = GameUi::default();
        ui.data.actor_id = Some(1);
        ui.data.current = Some(CurrentCharacterInfo {
            actor_id: 1,
            job,
            growth: 4,
            level: 60,
            expert_job: 0,
            expert_experience: 0,
        });
        ui.data.inventory.spaces.entry(0).or_default().insert(
            bag.slot,
            Item {
                slot: bag.slot,
                id: bag.id,
                durability: 1,
                ..Default::default()
            },
        );
        ui.data.details = vec![CharacterDetails {
            actor_id: 1,
            experience: 0,
            stats: CharacterStats { raw: vec![0; 83] },
            equipment: vec![EquippedItem {
                slot: 9,
                id: worn.id,
                durability: 1,
                look: worn.id,
                additional: 0,
                attribute: 0,
                enchant: 0,
                enhance_type: 0,
                enhance_value: 0,
                avatar_sockets: vec![],
            }],
            skills: vec![],
            creature_level: 0,
            extensions: [0; 3],
        }];
        // 与 test_weapon_switch_request.py 中执行原版虚函数的结果逐一对照。
        for state in 0..=55 {
            player.runtime.action.state = CharacterState::from_native(state);
            for slot in 0..=22 {
                let blocked = slot == 9 && matches!(state, 7 | 8 | 22 | 24 | 27 | 33 | 37);
                assert_eq!(
                    player.can_change_equipment(slot),
                    !blocked,
                    "{job} {state} {slot}"
                );
            }
        }
        let mut times = EquipmentCoolTimes::default();
        for (index, kind) in [
            None,
            Some(EventKind::ItemRightClicked(bag)),
            Some(EventKind::ItemRightClicked(worn)),
            Some(EventKind::ItemDropped {
                source: bag,
                destination: worn,
            }),
            Some(EventKind::ItemDropped {
                source: worn,
                destination: empty,
            }),
            Some(EventKind::Clicked),
        ]
        .into_iter()
        .enumerate()
        {
            for blocked in [true, false] {
                player.runtime.action.state = if blocked {
                    CharacterState::NormalAttack
                } else {
                    CharacterState::DashAttack
                };
                let mut events = Vec::new();
                if let Some(kind) = kind.clone() {
                    let confirm = matches!(kind, EventKind::Clicked);
                    let generation = if confirm {
                        ui.inventory.seal_remove = Some(Cell {
                            slot: bag.slot,
                            id: bag.id,
                        });
                        ui.manager.open(WindowKind::Popup(40), [0, 0])?;
                        Some(ui.manager.find(WindowKind::Popup(40)).unwrap().generation)
                    } else {
                        None
                    };
                    events.push(UiEvent {
                        control: ControlId(0),
                        name: if confirm {
                            "seal:accept".into()
                        } else {
                            String::new()
                        },
                        kind,
                        window_generation: generation,
                    });
                }
                let before = player.runtime.resources.outputs.len();
                let command = ui.inventory_events(
                    &assets,
                    &events,
                    &mut scene,
                    &mut player,
                    &mut None,
                    kind.is_none().then_some(bag.slot),
                    Some(&times),
                    0,
                )?;
                assert_eq!(player.runtime.resources.outputs.len(), before);
                if blocked {
                    assert!(command.is_none());
                    ui.chatting.update(&mut font, 0, false, false)?;
                    assert_eq!(ui.chatting.last_line(), Some(assets.strings.getStr(0x19f)?));
                } else {
                    assert!(
                        matches!(
                            command,
                            Some(InventoryCommand::Move(Command::Equip {
                                equipped: Cell { slot: 9, .. },
                                ..
                            }))
                        ),
                        "{job} {index}"
                    );
                }
            }
        }
        player.runtime.action.state = CharacterState::NormalAttack;
        times.start(9, 10000, 0);
        assert!(
            ui.inventory_events(
                &assets,
                &[],
                &mut scene,
                &mut player,
                &mut None,
                Some(bag.slot),
                Some(&times),
                1
            )?
            .is_none()
        );
        ui.chatting.update(&mut font, 1, false, false)?;
        assert_eq!(ui.chatting.last_line(), Some(assets.strings.getStr(0x19e)?));
        assert!(matches!(
            ui.inventory_events(
                &assets,
                &[],
                &mut scene,
                &mut player,
                &mut None,
                Some(bag.slot),
                None,
                2
            )?,
            Some(InventoryCommand::Move(Command::Equip { .. }))
        ));
    }
    Ok(())
}
