// 实际频道每场独立校验。固定输入的比较器另行核对全部字节、随机调用和双端逐帧结果。
include!("random_shoot_replay_test.rs");

/// 对照两个视角的实际状态跃迁。收招、末发回收之后的受击单列，不能算成换姿。
fn actor_states(c: &mut Case, data: &Value) -> Result<Vec<(i32, CharacterState)>> {
    let mut transitions = vec![CharacterState::Standing];
    let mut tail = None;
    let mut after = vec![];
    let skill = CharacterState::for_job(GunnerState::RandomShoot);
    for (index, (ms, _, packet)) in c.wire.iter().enumerate() {
        if packet.opcode != SET_STATE {
            ensure!(tail.is_none(), "外部动作中混入技能或物件消息");
            continue;
        }
        let Some(ObjectMessage::State(v)) =
            ObjectMessage::decode(packet, [0; 2], c.owner, |_| None)?
        else {
            anyhow::bail!("角色状态包解码失败");
        };
        let state = CharacterState::from_native(v.state.into());
        if state != skill && state != CharacterState::Standing && tail.is_none() {
            ensure!(transitions == [CharacterState::Standing, skill, CharacterState::Standing]);
            tail = Some(index);
        }
        if tail.is_some() {
            ensure!(
                state != skill && transitions.last() != Some(&state),
                "收招后多余的状态"
            );
            after.push((*ms, state));
        }
        if transitions.last() != Some(&state) {
            transitions.push(state);
        }
    }
    ensure!(transitions.last() == Some(&CharacterState::Standing));
    let transitions = transitions
        .iter()
        .map(|s| format!("{s:?}"))
        .collect::<Vec<_>>();
    let shooting = shooting_state();
    let first = &c
        .frames
        .iter()
        .find(|f| f.2["state"] == shooting)
        .context("实录缺少技能起手")?
        .2;
    for remote in [false, true] {
        let mut actual = Vec::new();
        for frame in data["frames"].as_array().unwrap() {
            let row = if remote {
                let r = &frame[1][1 - c.seat as usize]["others"][0];
                assert_eq!(r["actor"], c.owner[1]);
                r
            } else {
                &frame[1][c.seat as usize]
            };
            let state = row["state"].as_str().context("角色状态缺失")?;
            if state == shooting {
                ensure!(row["motion"] == first["motion"], "两席动作资源不同");
                if actual.last() != Some(&state) {
                    ensure!(row["mp"] == first["mp"], "起手 MP 与控制席不同");
                }
            }
            actual.push(state);
        }
        actual.dedup();
        assert_eq!(actual, transitions, "{} remote={remote}", c.label);
    }
    if let Some(index) = tail {
        // 保留完整的后续动作记录，双方轨迹已核对。独立角色复放不注入地图 AI 的后续输入。
        c.wire.truncate(index);
    }
    Ok(after)
}

/// 71CE5D…71CEC4 对三个轴独立取余。带入该发的实录位置、方向和角度，其余字段须逐字节一致。
/// 运动是否合法另由 observe 通过正式 PTL 接收入口检查。
fn check_emission(
    mut expected: PassiveObjectPacket,
    actual: &PeerMessage,
    origin: [i32; 3],
    span: [i32; 3],
) -> Result<[u16; 2]> {
    let packet = PassiveObjectPacket::decode_body(&actual.body)?;
    let [x, y, z] = packet.motion.position;
    let [width, depth, height] = span;
    let relative = |v: i32, center: i32, size: i32| {
        (0..i64::from(size)).contains(&(i64::from(v) - i64::from(center) + i64::from(size / 2)))
    };
    ensure!(
        relative(x, origin[0], width) && relative(y, origin[1], depth) && (0..height).contains(&z),
        "范围弹落点越界 {:?} {:?} {:?}",
        packet.motion.position,
        origin,
        span
    );
    // 实际频道的各类对象共用编号分配器，单角色复放没有其他创建者。域和具体生命期分别核对。
    ensure!(expected.identity[0] == packet.identity[0], "发射席错误");
    expected.identity = packet.identity;
    expected.motion.position = packet.motion.position;
    expected.motion.right = x >= origin[0];
    expected.motion.yaw = packet.motion.yaw;
    expected.motion.pitch = packet.motion.pitch;
    expected.motion.roll = packet.motion.roll;
    ensure!(
        expected.encode_body()? == actual.body,
        "发射身份、方向或 PTL 参数不符"
    );
    Ok(packet.identity)
}

/// 旧、新两端都应按各自的报文顺序创建和注销。观察端允许分批抵达，但每个采样必须对应已发送的连续前缀。
fn verify_frames(c: &Case, replay: &Replay, data: &Value, span: [i32; 3]) -> Result<usize> {
    assert_eq!(replay.messages.len(), c.wire.len(), "{}", c.label);
    let mut identities = BTreeMap::new();
    let mut issued = BTreeSet::new();
    let mut active = vec![];
    let mut removed = 0usize;
    let mut history = vec![(0, active.clone(), removed)];
    for ((t, sent), (ms, _, actual)) in replay.messages.iter().zip(&c.wire) {
        ensure!(ms >= t, "报文采集早于发射帧");
        assert_eq!(sent.opcode, actual.opcode, "{} {ms}", c.label);
        match ObjectMessage::decode(sent, [0; 2], c.owner, |_| None)? {
            Some(ObjectMessage::Create(v)) => {
                let row = &c.frames.iter().find(|f| f.0 == *t).context("缺发射帧")?.2;
                let actual_id = check_emission(
                    v.clone(),
                    actual,
                    serde_json::from_value(row["position"].clone())?,
                    span,
                )?;
                assert!(issued.insert(actual_id), "复用了已发布的范围弹身份");
                assert!(identities.insert(v.identity, actual_id).is_none());
                active.push((v.index, actual_id));
            }
            Some(ObjectMessage::Destroy(id)) => {
                let expected_id = identities.remove(&id).context("注销前没有创建")?;
                assert_eq!(
                    dnf_protocol::peer::DestroyObjectPacket(expected_id).message(),
                    *actual
                );
                active.retain(|(_, identity)| *identity != expected_id);
                removed += 1;
            }
            _ => {
                assert_eq!(sent, actual);
                continue;
            }
        }
        history.push((*t, active.clone(), removed));
    }
    assert!(identities.is_empty() && active.is_empty());
    let mut cursor = 0;
    for frame in data["frames"].as_array().unwrap() {
        let t = frame[0].as_i64().unwrap() as i32;
        for remote in [false, true] {
            let row = if remote {
                &frame[1][1 - c.seat as usize]["others"][0]
            } else {
                &frame[1][c.seat as usize]
            };
            let objects: Vec<(u16, [u16; 2], Option<u8>, bool)> =
                serde_json::from_value(row["passive_object_states"].clone())?;
            assert_eq!(
                row["passive_objects"],
                json!(objects.iter().map(|o| o.0).collect::<Vec<_>>())
            );
            ensure!(objects.iter().all(|o| o.2.is_none()), "范围弹出现额外状态");
            if !remote {
                ensure!(objects.iter().all(|o| o.3), "控制席存在无攻击的范围弹");
            }
            let ids = objects.iter().map(|v| (v.0, v.1)).collect::<Vec<_>>();
            if remote {
                let count = &row["received_removals"];
                cursor = (cursor..history.len())
                    .find(|&i| history[i].0 <= t && history[i].1 == ids && history[i].2 == *count)
                    .with_context(|| {
                        format!("{} 观察端 {t} 对象或累计注销不符 {ids:?} {count}", c.label)
                    })?;
            } else {
                let i = history.partition_point(|step| step.0 <= t) - 1;
                assert_eq!(history[i].1, ids, "{} 控制端 {t}", c.label);
            }
        }
    }
    assert_eq!(cursor + 1, history.len());
    Ok(removed)
}

/// 由双客户端驱动传入原始文件。每席都必须独立通过正式控制与接收入口。
#[test]
#[ignore = "需要双客户端 objects/session.json 实录"]
fn random_shoot_free_recording() -> Result<()> {
    let a = archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    let paths = std::env::var_os("DNF_RANDOM_SHOOT_SESSIONS").context("缺少原始双端实录")?;
    let mut results = vec![];
    for path in std::env::split_paths(&paths) {
        let data: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        for seat in [0, 1] {
            let mut c = load_case(&a, &path.display().to_string(), seat, &data)?;
            let after = actor_states(&mut c, &data)?;
            let mut p = player(&a, &catalog, &c, false)?;
            let span = RandomShoot::emission_range(&p.runtime, &mut p.skill_environment.modifier)?;
            let replay = control(&a, &catalog, &c, None)?;
            let removed = verify_frames(&c, &replay, &data, span)?;
            observe(&a, &catalog, &c)?;
            results.push(json!({
                "session":path,
                "seat":seat,
                "frames":c.frames.len()+1,
                "states":replay.states,
                "objects":removed,
                "final_pose_at_limit_ms":replay.final_pose_at_limit,
                "after":after.iter().map(|(ms,s)|(*ms,format!("{s:?}"))).collect::<Vec<_>>()
            }));
        }
    }
    ensure!(!results.is_empty());
    println!("RANDOM_SHOOT {}", json!(results));
    Ok(())
}

/// 用正式发射器构造原包，在抽样边界及同席编号之外逐项篡改单一字段，确保校验不会掩盖坏包。
#[test]
fn random_shoot_capture_rejects_wrong_emission() -> Result<()> {
    /// 旧版和当前源码共同使用男、女神枪手两份输入，顺序按职业表固定。
    const GUNNERS: [u8; 2] = [2, 5];
    let archive = archive()?;
    for job in GUNNERS {
        let mut p = actor(
            &archive,
            job,
            GunnerWeapon::AutomaticPistol.index(),
            1,
            false,
        )?;
        let origin = p.runtime.position();
        let span = RandomShoot::emission_range(&p.runtime, &mut p.skill_environment.modifier)?;
        step(&mut p, 1, true, &[])?;
        step(&mut p, 2, false, &[])?;
        let mut messages = vec![];
        p.objects.publish_creations(0, &mut messages)?;
        let msg = messages
            .iter()
            .find(|v| v.opcode == CREATE_PASSIVE_OBJECT)
            .context("首发缺少 15h")?;
        let original = PassiveObjectPacket::decode_body(&msg.body)?;
        assert_eq!(
            check_emission(original.clone(), msg, origin, span)?,
            original.identity
        );
        let rejected = |bad: PassiveObjectPacket| -> Result<()> {
            let packet = PeerMessage {
                body: bad.encode_body()?,
                ..msg.clone()
            };
            assert!(check_emission(original.clone(), &packet, origin, span).is_err());
            Ok(())
        };
        for (axis, start) in [origin[0] - span[0] / 2, origin[1] - span[1] / 2, 0]
            .into_iter()
            .enumerate()
        {
            for outside in [start - 1, start + span[axis]] {
                let mut bad = original.clone();
                bad.motion.position[axis] = outside;
                bad.motion.right = bad.motion.position[0] >= origin[0];
                rejected(bad)?;
            }
        }
        let mut bad = original.clone();
        bad.motion.right = !bad.motion.right;
        rejected(bad)?;
        let mut bad = original.clone();
        bad.identity[0] = passive_network(1);
        rejected(bad)?;
        let mut bad = original.clone();
        bad.motion.life += 1;
        rejected(bad)?;
    }
    Ok(())
}
