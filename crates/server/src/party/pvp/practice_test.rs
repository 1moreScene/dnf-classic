//! 练习房沿用普通房的八席快照，但只有本人能看到，也不能转为计分房。
use super::*;

/// 同名普通房仍公开，私有练习室不能靠猜房号、分配第二席或置全准备开局。
#[test]
fn practice_is_private_and_never_ready() -> Result<()> {
    let mut registry = PartyRegistry::default();
    let mut practice = Room::new(51, 1, 0, "正在进行决斗练习".into(), 0, String::new(), true);
    assert!(practice.join(21));
    assert_eq!(practice.info.seat(21), Some(0));
    assert_eq!(practice.info.group(21), Some(0));
    assert!(!practice.join(22));
    assert!(!practice.joinable(51));
    assert!(practice.info.check_start(&[true; 8]).is_err());
    let private = PvpRoomInfo::list_body(std::iter::once(&practice.info))?;
    let parsed = PvpRoomInfo::parse_list(&private)?;
    assert_eq!(parsed[0].state.mode, PRACTICE);
    assert_eq!(parsed[0].seats.mode, PRACTICE);
    assert!(
        parsed[0].seats.changes[1..]
            .iter()
            .all(|s| s.actor == EMPTY && s.team == CLOSED)
    );
    let mut public = Room::new(51, 2, 0, "正在进行决斗练习".into(), 0, String::new(), false);
    assert!(public.join(22));
    assert!(public.joinable(51));
    registry.rooms.insert(1, practice);
    registry.rooms.insert(2, public);
    assert_eq!(registry.pvp_room(21), Some(1));
    let visible = PvpRoomInfo::parse_list(&registry.pvp_list(51)?.body)?;
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].state.room, 2);
    assert_eq!(visible[0].seat(21), None);
    Ok(())
}
