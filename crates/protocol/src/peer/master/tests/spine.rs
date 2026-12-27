//! 第一脊椎及第二脊椎相关的交接、创建、行为和注销时序。
use super::*;

/// 82823C → 4FA610 的 23010，轨迹和空附加区来自隔离执行的 15h 样本。
fn wisp_creation(owner: [u16; 2], identity: [u16; 2]) -> Result<PeerMessage> {
    let p = PassiveObjectPacket {
        owner,
        identity,
        secondary: [u16::MAX, 0],
        index: 23010,
        parameter: 17,
        motion: ParticleMovement {
            position: [520, 170, 40],
            right: false,
            axes: [2, 3, 0],
            first: [[50, 100], [50, 100], [0; 2]],
            second: [[1500, 3000], [1500, 3000], [0; 2]],
            changing_term: 5000,
            changing_type: 0,
            gravity: 0,
            rotation: [120, 0, 0],
            life: 2211,
            landing: 0,
            alpha: [100; 2],
        },
        data: vec![],
    };
    Ok(PeerMessage {
        kind: 2,
        opcode: CREATE_PASSIVE_OBJECT,
        body: p.encode_scaled_particle(0.03)?,
    })
}

/// 房主刚接回 603，发射的 23010 在频道确认前已经销毁。17h 使用光球自己的双标识。
#[test]
fn spine_wisp_creation_before_removal() -> Result<()> {
    let mut q = Assignments::default();
    let object = [0x211, 10001];
    let master = ObjectMessage::SetMaster { object, actor: 11 }.message()?;
    let id = [passive_network(0), 113];
    let create = wisp_creation(object, id)?;
    let remove = DestroyObjectPacket(id).message();
    q.submit(master.clone());
    assert!(q.outbound(create.clone()).is_none());
    for other in [[passive_network(1), id[1]], [id[0], id[1] + 1]] {
        let independent = DestroyObjectPacket(other).message();
        assert_eq!(q.outbound(independent.clone()), Some(independent));
    }
    assert!(q.outbound(remove.clone()).is_none());
    assert!(q.ready.is_empty());
    q.confirm(&master.body);
    q.confirm(&master.body);
    assert_eq!(q.ready, [master, create, remove.clone()]);
    assert_eq!(q.outbound(remove.clone()), Some(remove));
    Ok(())
}

/// 15h 的子物件也可以成为后继 15h、09h、33h 和 13h 的来源。两个委派相互独立。
#[test]
fn spine_passive_chain_during_transfer() -> Result<()> {
    let mut q = Assignments::default();
    let first = [0x211, 10001];
    let next = [0x211, 10002];
    let a = ObjectMessage::SetMaster {
        object: first,
        actor: 11,
    }
    .message()?;
    let b = ObjectMessage::SetMaster {
        object: next,
        actor: 11,
    }
    .message()?;
    q.submit(a.clone());
    q.submit(b.clone());
    let parent = [passive_network(0), 113];
    let child = [passive_network(0), 114];
    let other = [passive_network(0), 115];
    let independent = wisp_creation(next, other)?;
    assert!(q.outbound(independent.clone()).is_none());
    let chain = [
        wisp_creation(first, parent)?,
        ObjectMessage::State(SetStatePacket {
            network_id: parent[0],
            object_id: parent[1],
            state: 3,
            arguments: vec![],
        })
        .message()?,
        SetParticlePacket {
            identity: parent,
            motion: None,
        }
        .message(),
        BehaviorPacket {
            source: parent,
            action: [0; 2],
            trigger: u16::MAX,
            behavior: 0,
            targets: vec![parent],
        }
        .message()?,
        wisp_creation(parent, child)?,
        DestroyObjectPacket(parent).message(),
        ObjectMessage::Hit(HitPacket {
            attacker: child,
            target: [0x111, 22],
            contact_x_bits: 520f32.to_bits(),
            contact_remaining: [170, 40, 5, 5, 5],
            stuck: false,
            random_seed: 11,
        })
        .message()?,
        DestroyObjectPacket(child).message(),
        // 父对象已撤销，本席另一创建者重新分配相同编号。
        wisp_creation([0x211, 10003], parent)?,
    ];
    for packet in &chain {
        assert!(q.outbound(packet.clone()).is_none(), "{packet:?}");
    }
    q.confirm(&a.body);
    assert_eq!(q.ready[0], a);
    assert_eq!(q.ready[1..], chain);
    q.ready.clear();
    let remove = DestroyObjectPacket(other).message();
    assert!(q.outbound(remove.clone()).is_none());
    q.confirm(&b.body);
    assert_eq!(q.ready, [b, independent, remove]);
    Ok(())
}

/// 频道撤销同一地图行的委派时，关联物件的编号也随队列释放。
#[test]
fn spine_drop_unconfirmed_creation() -> Result<()> {
    let mut q = Assignments::default();
    let object = [0x211, 10001];
    let pending = ObjectMessage::SetMaster { object, actor: 11 }.message()?;
    q.submit(pending.clone());
    let id = [passive_network(0), 113];
    assert!(q.outbound(wisp_creation(object, id)?).is_none());
    let remove = DestroyObjectPacket(id).message();
    assert!(q.outbound(remove.clone()).is_none());
    q.died(object[1]);
    q.confirm(&pending.body);
    assert!(q.ready.is_empty());
    assert_eq!(q.outbound(remove.clone()), Some(remove));
    Ok(())
}

/// 使用 4FAC9C 的普通无附加参数行，批量样本额外覆盖每行各自的身份。
fn summon_row(index: u16, uid: u16) -> SummonMonster {
    SummonMonster {
        index,
        level: 36,
        identity: [passive_network(0), uid],
        direction: 0,
        position: [520, 170, 500],
        action: 0,
        data: vec![],
        parameters: None,
        factory_argument: 0,
        field_2d50: 0,
    }
}

/// 81FB33 的章鱼每次一行。另送一份合并的 16h，确保后续基准和注销不会只跟随首行。
#[test]
fn spine_summon_before_motion() -> Result<()> {
    for rows in [
        vec![summon_row(250, 1)],
        vec![summon_row(252, 2), summon_row(253, 3)],
    ] {
        let mut q = Assignments::default();
        let source = [0x211, 10000];
        let master = ObjectMessage::SetMaster {
            object: source,
            actor: 11,
        }
        .message()?;
        let create = SummonPacket {
            channel: false,
            source,
            inherited: 0,
            team: 100,
            monsters: rows.clone(),
        }
        .message()?;
        q.submit(master.clone());
        let mut pending = vec![create];
        for row in rows {
            let object = row.identity;
            pending.push(
                ObjectMessage::Motion(MotionPacket {
                    object,
                    owner: [0x111, 11],
                    room: [1, 0],
                    position: row.position.map(f32::from),
                    velocity: [0.; 3],
                    acceleration: [0; 3],
                    remaining: [-1; 3],
                    direction: row.direction,
                })
                .message()?,
            );
            pending.push(
                ObjectMessage::State(SetStatePacket {
                    network_id: object[0],
                    object_id: object[1],
                    state: 0,
                    arguments: vec![],
                })
                .message()?,
            );
            pending.push(
                MpPacket {
                    identity: object,
                    value: 20,
                }
                .message(),
            );
            pending.push(
                MonsterTargetPacket {
                    identity: object,
                    target: [0x111, 22],
                }
                .message(),
            );
            pending.push(
                MonsterArmorPacket {
                    identity: object,
                    actor: 11,
                    condition: -1,
                    kind: 0,
                    index: 0,
                    active: true,
                }
                .message(),
            );
            // 不在委派队列里的攻击者和选敌者也依赖这次登记。
            pending.push(
                ObjectMessage::Hit(HitPacket {
                    attacker: [0x111, 11],
                    target: object,
                    contact_x_bits: 520f32.to_bits(),
                    contact_remaining: [170, 500, 5, 5, 5],
                    stuck: false,
                    random_seed: 11,
                })
                .message()?,
            );
            pending.push(
                MonsterTargetPacket {
                    identity: [0x211, 10003],
                    target: object,
                }
                .message(),
            );
            pending.extend(MonsterAICondition::messages(&[MonsterAICondition {
                object,
                hp: 0,
                allies: 1,
            }]));
            pending.push(DestroyObjectPacket(object).message());
        }
        for msg in &pending {
            assert!(q.outbound(msg.clone()).is_none(), "{msg:?}");
        }
        q.confirm(&master.body);
        assert_eq!(q.ready[0], master);
        assert_eq!(q.ready[1..], pending);
    }
    Ok(())
}

/// 48024 与 603 用不同身份，15h、16h 的来源均是祭司。子怪的 06 再独立约束首个目标。
#[test]
fn spine_circle_and_summon_assignment() -> Result<()> {
    let mut q = Assignments::default();
    let source = [0x211, 10002];
    let master = ObjectMessage::SetMaster {
        object: source,
        actor: 11,
    }
    .message()?;
    let circle_id = [passive_network(0), 17];
    let mut row = summon_row(603, 18);
    row.position[2] = 40;
    let child = row.identity;
    let mut data = SummonCircleData::base(row.index, 100, row.level);
    data[0] = 4;
    let circle = StationaryObjectPacket {
        owner: Some(source),
        identity: circle_id,
        index: SUMMON_CIRCLE,
        parameter: 0,
        direction: ObjectDirection::Left,
        position: [row.position[0], row.position[1], 0],
        data,
    }
    .message();
    let summon = SummonPacket {
        channel: false,
        source,
        inherited: 0,
        team: 100,
        monsters: vec![row],
    }
    .message()?;
    let end = DestroyObjectPacket(circle_id).message();
    let control = ObjectMessage::SetMaster {
        object: child,
        actor: 11,
    }
    .message()?;
    let target = MonsterTargetPacket {
        identity: child,
        target: [0x111, 22],
    }
    .message();
    let light = wisp_creation(child, [passive_network(0), 19])?;
    q.submit(master.clone());
    for msg in [&circle, &summon, &end] {
        assert!(q.outbound(msg.clone()).is_none());
    }
    q.submit(control.clone());
    assert!(q.outbound(target.clone()).is_none());
    assert!(q.outbound(light.clone()).is_none());
    q.confirm(&master.body);
    assert_eq!(q.ready, [master, circle, summon, end]);
    q.ready.clear();
    q.confirm(&control.body);
    assert_eq!(q.ready, [control, target, light]);
    Ok(())
}

/// 8540 的实测 33h → 34h 字段另见 test_gbl_attack_command.py。分别延迟来源和第二个受体。
#[test]
fn spine_behavior_before_command() -> Result<()> {
    let owner = [0x211, 10001];
    let master = ObjectMessage::SetMaster {
        object: owner,
        actor: 11,
    }
    .message()?;
    let source = [passive_network(0), 7];
    let existing = [0x211, 10000];
    let row = summon_row(250, 8);
    let child = row.identity;
    let summon = SummonPacket {
        channel: false,
        source: owner,
        inherited: 0,
        team: 100,
        monsters: vec![row],
    }
    .message()?;
    let object = StationaryObjectPacket {
        owner: Some(owner),
        identity: source,
        index: 8540,
        parameter: 0,
        direction: ObjectDirection::Left,
        position: [520, 170, 0],
        data: [],
    }
    .message();
    for (creation, targets) in [(object, vec![existing]), (summon, vec![existing, child])] {
        let mut q = Assignments::default();
        q.submit(master.clone());
        let behavior = BehaviorPacket {
            source,
            action: [0, 0],
            trigger: 0,
            behavior: 0,
            targets: targets.clone(),
        }
        .message()?;
        let mut pending = vec![creation, behavior];
        for target in targets {
            pending.push(
                SummonCommandPacket {
                    target,
                    controller: 11,
                    command: SummonCommand::Attack(1),
                }
                .message(),
            );
        }
        pending.push(DestroyObjectPacket(source).message());
        for msg in &pending {
            assert!(q.outbound(msg.clone()).is_none(), "{msg:?}");
        }
        // 另一行为的独立命令，即使同一受体，也不再跟随旧 33h。
        let independent = pending[2].clone();
        assert_eq!(q.outbound(independent.clone()), Some(independent));
        q.confirm(&master.body);
        assert_eq!(q.ready[0], master);
        assert_eq!(q.ready[1..], pending);
    }
    Ok(())
}

/// 16h 尚未广播时玩家和已在场的物件命中子怪。取消 06 不得吞掉玩家后续动作或物件的注销。
#[test]
fn spine_cancel_summon_preserves_independent_sender() -> Result<()> {
    let source = [0x211, 10000];
    let player = [0x111, 11];
    let shot = [passive_network(0), 3];
    let master = ObjectMessage::SetMaster {
        object: source,
        actor: 11,
    }
    .message()?;
    let next = ObjectMessage::SetMaster {
        object: [0x211, 10001],
        actor: 22,
    }
    .message()?;
    let row = summon_row(250, 4);
    let child = row.identity;
    let create = SummonPacket {
        channel: false,
        source,
        inherited: 0,
        team: 100,
        monsters: vec![row],
    }
    .message()?;
    let movement = ObjectMessage::Motion(MotionPacket {
        object: player,
        owner: player,
        room: [1, 0],
        position: [520., 170., 0.],
        velocity: [0.; 3],
        acceleration: [0; 3],
        remaining: [-1; 3],
        direction: 0,
    })
    .message()?;
    let state = ObjectMessage::State(SetStatePacket {
        network_id: player[0],
        object_id: player[1],
        state: 0,
        arguments: vec![],
    })
    .message()?;
    let remove = DestroyObjectPacket(shot).message();
    for died in [false, true] {
        let mut q = Assignments::default();
        q.submit(master.clone());
        assert!(q.outbound(create.clone()).is_none());
        for attacker in [player, shot] {
            let hit = ObjectMessage::Hit(HitPacket {
                attacker,
                target: child,
                contact_x_bits: 520f32.to_bits(),
                contact_remaining: [170, 500, 5, 5, 5],
                stuck: false,
                random_seed: 11,
            })
            .message()?;
            assert!(q.outbound(hit).is_none());
        }
        assert!(q.outbound(remove.clone()).is_none());
        for msg in [&movement, &state] {
            assert_eq!(q.outbound(msg.clone()), Some(msg.clone()));
        }
        if died {
            q.died(source[1]);
            assert_eq!(q.ready, [remove.clone()]);
        } else {
            q.submit(next.clone());
            q.confirm(&next.body);
            assert_eq!(q.ready, [remove.clone(), next.clone()]);
        }
        q.confirm(&master.body);
        assert!(!q.ready.contains(&create));
    }
    Ok(())
}
