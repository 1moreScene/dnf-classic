use super::*;

/// 用同为有效 UTF-8 的 D2 BB 核验 GBK 固定行及变长姓名走相同的解码路径。
fn sample() -> Entry {
    Entry {
        character_id: 0x78563412,
        name: "一".into(),
        level: 51,
        job: 2,
        grow: 0x11,
        channel: 10,
        online: true,
        blocks_owner: false,
    }
}

/// 首次表、添加应答、状态和删除通知按原始字段位置分别核对。
#[test]
fn friend_wire() -> Result<()> {
    let e = sample();
    let frame = list_frame(std::slice::from_ref(&e))?;
    let mut raw = b"\x01\x0a\x00\x01\xd2\xbb".to_vec();
    raw.resize(34, 0);
    raw.extend(b"\x33\x00\x02\x11\x12\x34\x56\x78\x0a");
    assert_eq!((frame.kind, frame.opcode, &frame.body), (0, 56, &raw));
    assert_eq!(parse_notice(&frame)?, Some(Notice::List(vec![e.clone()])));
    assert_eq!(parse_notice(&list_frame(&[])?)?, Some(Notice::List(vec![])));

    let command = b"\x02\0\0\0\xd2\xbb";
    assert_eq!(request_name(command)?, "一");
    let mut reply = vec![1];
    reply.extend(command);
    let mut add = reply.clone();
    add.extend(b"\x33\x02\x11\x12\x34\x56\x78\x0a\x0a");
    assert_eq!(e.add_body()?, add);
    assert_eq!(
        parse_reply(&add, &Request::Add(e.name.clone()))?,
        Ok(Change::Added(e.clone()))
    );
    assert_eq!(
        parse_reply(&reply, &Request::Remove(e.name.clone()))?,
        Ok(Change::Removed(e.name.clone()))
    );
    let mut frame = Frame {
        kind: 1,
        opcode: 64,
        body: reply,
    };
    assert!(matches_target(&frame, command));
    assert!(!matches_target(&frame, b"\x02\0\0\0\xbc\xd7"));
    assert_eq!(parse_notice(&frame)?, Some(Notice::Removed(e.name.clone())));
    frame.kind = 0;
    assert_eq!(parse_notice(&frame)?, None);
    frame.kind = 1;
    frame.opcode = 129;
    assert_eq!(
        parse_notice(&frame)?,
        Some(Notice::Unblocked(e.name.clone()))
    );
    for (online, channel, opcode) in [(true, 10, 54), (false, 255, 55)] {
        let mut entry = e.clone();
        entry.online = online;
        entry.channel = channel;
        entry.blocks_owner = true;
        let frame = entry.status_frame()?;
        assert_eq!((frame.kind, frame.opcode), (0, opcode));
        assert_eq!(
            parse_notice(&frame)?,
            Some(Notice::Status {
                name: e.name.clone(),
                channel,
                online,
                blocks_owner: true
            })
        );
        assert_eq!(parse_notice(&Frame { kind: 1, ..frame })?, None);
    }
    Ok(())
}

/// 截断、重复行、空名、缺终止符、非零填充和不一致的频道号不能写入客户端缓存。
#[test]
fn friend_invalid_wire() -> Result<()> {
    let e = sample();
    let list = list_frame(std::slice::from_ref(&e))?;
    for frame in [&list, &e.status_frame()?] {
        for n in 0..frame.body.len() {
            let mut cut = frame.clone();
            cut.body.truncate(n);
            assert!(parse_notice(&cut).is_err());
        }
        let mut extra = frame.clone();
        extra.body.push(0);
        assert!(parse_notice(&extra).is_err());
    }
    for (at, byte) in [(0, 33), (2, 2), (3, 0), (4, 0), (33, 1), (42, 255)] {
        let mut invalid = list.clone();
        invalid.body[at] = byte;
        assert!(parse_notice(&invalid).is_err());
    }
    let mut invalid = list.clone();
    invalid.body[4..34].fill(b'a');
    assert!(parse_notice(&invalid).is_err());
    let dup = list_frame(&[e.clone(), e.clone()])?;
    assert!(parse_notice(&dup).is_err());
    assert!(list_frame(&vec![e.clone(); 33]).is_err());
    let cmd = Request::Add(e.name.clone());
    let add = e.add_body()?;
    for n in 0..add.len() {
        assert!(parse_reply(&add[..n], &cmd).is_err());
    }
    assert_eq!(parse_reply(&[0, 18], &cmd)?, Err(18));
    let mut body = vec![1, 0, 0, 0, b'a'];
    body.resize(16, 0);
    assert_eq!(request_name(&body)?, "a");
    body[15] = 1;
    assert!(request_name(&body).is_err());
    assert!(request_name(&[0; 4]).is_err());
    Ok(())
}
