//! 67DB90 落地时的定点后继。对照 4FA3A0 的归属、位置、方向和附加区。
use super::*;

/// 方向 4 对 22210、22259 只增加一个 WORD 的解析资格，不能推广到普通弹体或重火器。
#[test]
fn spitfire_napalm_stationary_direction() -> Result<()> {
    let packet = StationaryObjectPacket {
        owner: Some([0xf001, 9]),
        identity: [0xf001, 10],
        index: 22210,
        parameter: 817,
        direction: ObjectDirection::Neutral,
        position: [-42, 300, 0],
        data: 304u16.to_le_bytes(),
    };
    for index in [22210, 22259, 23038, 23039, 23042] {
        let p = StationaryObjectPacket { index, ..packet };
        let body = p.message().body;
        assert_eq!(body[22], 4);
        assert_eq!(&body[29..35], &[2, 0, 0, 0, 48, 1]);
        assert_eq!(StationaryObjectPacket::<2>::decode_body(&body)?, p);
        assert!(StationaryObjectPacket::<0>::decode_body(&body).is_err());
        let mut wrong = body.clone();
        wrong[22] = ObjectDirection::Random as u8;
        assert!(StationaryObjectPacket::<2>::decode_body(&wrong).is_err());
        let secondary = p.message_with_secondary([0x111, 2]);
        assert!(StationaryObjectPacket::<2>::decode_body(&secondary.body).is_err());
        let wider = p.message_with_additional_data(&304u32.to_le_bytes());
        assert!(StationaryObjectPacket::<4>::decode_body(&wider.body).is_err());
    }
    for index in [22001, 22200, 22201, 22204, 22209, 22219, 22258] {
        let p = StationaryObjectPacket { index, ..packet };
        assert!(StationaryObjectPacket::<2>::decode_body(&p.message().body).is_err());
        for direction in [ObjectDirection::Left, ObjectDirection::Right] {
            let horizontal = StationaryObjectPacket { direction, ..p };
            assert_eq!(
                StationaryObjectPacket::<2>::decode_body(&horizontal.message().body)?,
                horizontal
            );
        }
    }
    Ok(())
}
