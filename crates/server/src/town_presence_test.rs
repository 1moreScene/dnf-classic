use super::*;

/// 两条同号身份分别来自街道与组队，换区后只保留频道消息及其原始顺序。
#[test]
fn area_change_keeps_channel_order() {
    let out = Outbox::default();
    out.queue_area(&notification(wire::USERINFO, vec![1]));
    out.queue(&notification(wire::USERINFO, vec![2]));
    out.queue_area(&notification(town::USER_MOVE, vec![3]));
    out.queue(&notification(wire::party::REQUEST, vec![4, 5]));
    out.discard_area();
    let pending = out.0.lock().unwrap();
    assert_eq!(pending.bytes, 3);
    assert_eq!(pending.frames.len(), 2);
    assert_eq!(pending.frames[0].frame.body, [2]);
    assert_eq!(pending.frames[1].frame.body, [4, 5]);
}

/// 不消耗队列模拟慢连接。达到上限后先淘汰移动，可靠通知仍然保序，无法保留则断开。
#[test]
fn slow_receiver_preserves_departure() {
    let outbox = Outbox::default();
    let status = user_state(1);
    let movement = notification(town::USER_MOVE, vec![0; 9]);
    let leave = notification(town::CITRIS_NOTIFICATION_6, 1u16.to_le_bytes().to_vec());
    for _ in 1..MAX_PENDING_COUNT {
        outbox.queue(&status);
    }
    outbox.queue(&movement);
    assert!(outbox.queue(&leave));
    assert!(!outbox.queue(&movement));
    {
        let pending = outbox.0.lock().unwrap();
        assert!(!pending.overflow);
        assert_eq!(pending.frames.len(), MAX_PENDING_COUNT);
        assert_eq!(pending.frames.back().unwrap().frame.opcode, leave.opcode);
        assert_eq!(
            pending.bytes,
            status.body.len() * (MAX_PENDING_COUNT - 1) + leave.body.len()
        );
    }
    assert!(!outbox.queue(&status));
    assert!(outbox.0.lock().unwrap().overflow);
}

/// 26029 的气球取公开身份中的宠物编号。63000 对应 Faras 种类 1，首次出战为 1 级。
#[test]
fn equipment_title_creature_profile() -> Result<()> {
    use wire::player::{CharacterDetails, CurrentCharacterInfo};

    let fixture = crate::db::TestDatabase::new()?;
    let pvf = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    let mut store = crate::Store::open(&fixture.path, &crate::Resources::Files(pvf))?;
    fixture.connect(&[1])?.execute(
        "INSERT INTO character_items(character_id,space,slot,item_id) VALUES(1,3,10,26029),(1,3,19,63000)",
        [],
    )?;
    let mut row = store.list(1)?.pop().unwrap();
    // 依次出战、卸下、再次出战和已到期。复用同一角色，避免上一份资料中的非零编号残留。
    for (space, expires, pet) in [(3, 0, 63000), (7, 0, 0), (3, 0, 63000), (3, 1, 0)] {
        store.database.execute(
            "UPDATE character_items SET space=?1,expires_at=?2 WHERE character_id=1 AND item_id=63000",
            [space, expires],
        )?;
        let (frames, ..) = store.player_frames(&mut row, 17, crate::stamina::Phase::Login)?;
        let mut users = frames.iter().filter(|f| f.opcode == wire::USERINFO);
        let mut profile = None;
        let public = CurrentCharacterInfo::read_users(&users.next().unwrap().body, |id, p| {
            profile = Some((id, p.creature_item));
        })?;
        assert_eq!(profile, Some((17, pet)));
        let details = CharacterDetails::parse(&users.next().unwrap().body)?;
        assert_eq!(details.len(), 1);
        let detail = &details[0];
        assert_eq!(
            (detail.actor_id, detail.creature_level),
            (17, u8::from(pet != 0))
        );
        for (slot, expected) in [(10, Some(26029)), (19, (pet != 0).then_some(pet))] {
            let appearance = &public[&17].0.appearance;
            assert_eq!(
                appearance.iter().find(|a| a.slot == slot).map(|a| a.item),
                expected
            );
            assert_eq!(
                detail
                    .equipment
                    .iter()
                    .find(|a| a.slot == slot)
                    .map(|a| a.id),
                expected
            );
        }
    }
    Ok(())
}
