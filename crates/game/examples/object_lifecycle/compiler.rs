//! ACT 读取边界、指令执行与真实召唤物的离屏核对。
use super::*;
use dnf_game::action::{ColorEffect, JumpOut, Message, Number};

/// 走与 OBJ 相同的播放编译器。每个用例独立建立动作计时器和随机源。
fn commands(raw: &str, event: Event, seed: u32) -> Result<Vec<Command>> {
    let doc = dnf_game::action::playback_document(raw.as_bytes())?;
    let p = Program::compile_for_playback(&doc)?;
    let mut state = State::new(&p, 0);
    let subject = Subject {
        frame: 0,
        me: Candidate {
            network: None,
            ..member(0, 0)
        },
        objects: &[],
        master: None,
        attacker: None,
        hit: None,
        removed: None,
    };
    Ok(state.dispatch(
        &p,
        event,
        0,
        &mut Default::default(),
        &mut SeededRandom { seed },
        &subject,
    ))
}

/// 未识别的条件截断本组，前缀和空槽均须保留，下一组的合法指令仍可执行。
fn boundaries() -> Result<()> {
    let script = "[TRIGGER] [WHICH] [PLAYER] [DO BEHAVIOR] [ME] 1 [/TRIGGER]
    [TRIGGER] [DO BEHAVIOR] [ME] 0 [IS IN POS] [DO BEHAVIOR] [ME] 1 [/TRIGGER]
    [TRIGGER] [DO BEHAVIOR] [ME] 99 [DO BEHAVIOR] [ME] 2 [/TRIGGER]
    [BEHAVIOR] [SET Z ACCEL] -2000 [DISTROY] [DESTROY] [/BEHAVIOR]
    [BEHAVIOR] [DESTROY] [/BEHAVIOR] [BEHAVIOR] [SET COLOR] 4 5 6 [/BEHAVIOR]";
    ensure!(Program::compile(&ActionDocument::parse(script.as_bytes())?).is_err());
    let c = commands(script, Event::Tick, 0)?;
    ensure!(
        matches!(
            &c[..],
            [
                Command::ZAcceleration(Number::Fixed(-2000)),
                Command::SetColor([4, 5, 6])
            ]
        ),
        "{c:?}"
    );
    let bad = "[TRIGGER] [WHICH] [ME] [DO BEHAVIOR] [ME] 0 [/TRIGGER]
    [BEHAVIOR] [SET SPEED] [Z AXIS] [/SET SPEED] [/BEHAVIOR]";
    ensure!(commands(bad, Event::Tick, 0).is_err());
    // 省略组尾后，第一个非成员被列表消耗，后面的 DO BEHAVIOR 仍应可达。
    let filters = "[TRIGGER] [WHICH] [ME] [IS TEAM] [MY TEAM] [IS END MAP]
    [IS OBJECT TYPE] [CHARACTER] [IS END MAP] [DO BEHAVIOR] [ME] 0 [/TRIGGER]
    [BEHAVIOR] [SET FRAME] 7 [/BEHAVIOR]";
    ensure!(matches!(
        &commands(filters, Event::Tick, 0)?[..],
        [Command::Frame(7)]
    ));
    let malformed="[BEHAVIOR] [SET FRAME] 8 [BEHAVIOR] [TRIGGER] [ON END ACTION] [DO BEHAVIOR] [ME] 1 [/TRIGGER]
    [BEHAVIOR] [SET FRAME] 2 [/BEHAVIOR]";
    ensure!(commands(malformed, Event::End, 0)?.is_empty());
    ensure!(matches!(
        &commands(malformed, Event::Exit, 0)?[..],
        [Command::Frame(2)]
    ));
    Ok(())
}

/// 按原归档检查漏写轴、错位透明度和未知枚举。严格诊断和播放值相互独立。
fn particle_inputs(pvf: &Archive) -> Result<Value> {
    use dnf_pvf::particle::ParticleDocument;
    let mut samples = vec![];
    for path in [
        "character/swordman/effect/particle/dotareadust.ptl",
        "monster/newmonsters/gbl/acidra/particle/bubble.ptl",
        "monster/coldboy/particle/dust.ptl",
    ] {
        let bytes = pvf.read(path)?;
        ensure!(!ParticleDocument::parse(&bytes)?.diagnostics.is_empty());
        let d = ParticleDocument::parse_for_playback(&bytes)?;
        ensure!(d.diagnostics.is_empty());
        samples.push(json!([
            d.axes[0].kind,
            d.axes[0].first,
            d.transparency,
            d.area
        ]));
    }
    Ok(json!(samples))
}

/// 用两个同帧音效检查等权和低总权重，漏选必须保持静音。
fn sound() -> Result<Vec<i32>> {
    let raw = "[MOTION] [SOUND PROBABILITY] `A` 0 10 `B` 0 20 [/SOUND PROBABILITY] [/MOTION]";
    (0..50)
        .map(|seed| {
            Ok(match &commands(raw, Event::Frame(0), seed)?[..] {
                [Command::Sound(name)] if name == "A" => 1,
                [Command::Sound(name)] if name == "B" => 2,
                [] => 0,
                _ => anyhow::bail!("invalid weighted sound"),
            })
        })
        .collect()
}

/// 颜色四通道、缩放与寿命使用同一计时基准。
fn colors() -> Result<Value> {
    let raw = "[TRIGGER] [DO BEHAVIOR] [ME] 0 [/TRIGGER]
    [BEHAVIOR] [COLOR CHANGE EFFECT] [EFFECT RED START] 255 [EFFECT RED END] 150
    [EFFECT GREEN START] 255 [EFFECT GREEN END] 20 [EFFECT BLUE START] 255
    [EFFECT BLUE END] 0 [EFFECT ALPHA END] 120 [CHANGE SIZE START] 100 [CHANGE SIZE END] 200
    [CHANGE TIME] 1000 [LIFE TIME] 1200 [/COLOR CHANGE EFFECT] [/BEHAVIOR]";
    let c = commands(raw, Event::Tick, 0)?;
    let [Command::ColorChange(params)] = &c[..] else {
        anyhow::bail!("missing color effect")
    };
    let mut state = None;
    ColorEffect::apply(&mut state, *params, 10);
    let effect = state.unwrap();
    Ok(json!([10, 510, 1210, 1211].map(|t| effect.sample(t))))
}

/// 原版发送器的固定输入，Python 逐字节核对。每个长度的截断都不得产生可用对象。
fn summon_bytes(jump: JumpOut) -> Result<Value> {
    let mut bodies = Vec::new();
    let options = SummonOptions::equipment(1350);
    for actor in [
        SummonActor::Monster(None),
        SummonActor::Monster(Some(jump.encode())),
        SummonActor::Apc,
    ] {
        let apc = actor == SummonActor::Apc;
        let p = SummonActorPacket {
            source: [0xf001, 7],
            identity: [if apc { APC_NETWORK } else { 0xf001 }, 113],
            index: 1000,
            team: 3,
            level: 35,
            right: true,
            position: [120, 61, 10],
            stat: if apc { 27 } else { 34 },
            actor,
            options,
        };
        let msg = p.message()?;
        ensure!(SummonActorPacket::decode(msg.opcode, &msg.body)? == p);
        for n in 0..msg.body.len() {
            ensure!(SummonActorPacket::decode(msg.opcode, &msg.body[..n]).is_err())
        }
        let mut extra = msg.body.clone();
        extra.push(0);
        ensure!(SummonActorPacket::decode(msg.opcode, &extra).is_err());
        bodies.push(msg.body);
    }
    bodies.push(
        SummonCircleData {
            index: 1000,
            team: 3,
            level: 35,
            options,
        }
        .encode()
        .to_vec(),
    );
    Ok(json!(bodies))
}

/// 分别校验四种可由被动对象发起的命令，检查每个截断位置和多余参数。
fn summon_commands() -> Result<Vec<Vec<u8>>> {
    let script = "[TRIGGER] [DO BEHAVIOR] [ME] 0 [/TRIGGER] [BEHAVIOR]
      [SEND MESSAGE] [ATTACK_COMMAND] 6 [SEND MESSAGE] [MOVE_COMMAND] 1 -2 3 -4
      [SEND MESSAGE] [ETC_COMMAND] 1 0 1000 [SEND MESSAGE] [RISE_COMMAND]
      [SEND MESSAGE] [DIE_COMMAND] 1 [/BEHAVIOR]";
    let input = commands(script, Event::Tick, 0)?;
    ensure!(input.len() == 5);
    let mut bodies = Vec::new();
    for cmd in input {
        let Command::Message(msg) = cmd else {
            anyhow::bail!("missing ACT command")
        };
        let Some(command) = msg.from_passive() else {
            ensure!(msg == Message::Etc([1, 0, 1000]));
            continue;
        };
        let p = SummonCommandPacket {
            target: [0xf001, 113],
            controller: 7,
            command,
        };
        let mut b = p.message().body;
        ensure!(SummonCommandPacket::decode(&b)? == p);
        for i in 0..b.len() {
            ensure!(SummonCommandPacket::decode(&b[..i]).is_err());
        }
        bodies.push(b.clone());
        b.push(0);
        ensure!(SummonCommandPacket::decode(&b).is_err());
    }
    Ok(bodies)
}

/// 两个世界分别装入真实 MOB 和 APC。非控制端即使先走过整段动画也不能提前进入待机。
fn summon_peers(pvf: &Archive, jump: JumpOut) -> Result<Value> {
    use dnf_pvf::summon::Kind as Actor;
    let mut result = vec![];
    for (kind, index, circle, jump) in [
        (Actor::Monster, 1000, true, None),
        (Actor::Monster, 1000, false, Some(jump)),
        (Actor::Apc, 10401, false, None),
    ] {
        let mut left = Summons::default();
        let mut right = Summons::default();
        let mut world = ObjectWorld::default();
        for (set, remote) in [(&mut left, false), (&mut right, true)] {
            set.create_at(
                pvf,
                SummonRequest {
                    owner: OWNER,
                    target: [102, 83, 0],
                    right: true,
                    kind,
                    index,
                    level: 50,
                    limit: 0,
                    duration: 2000,
                },
                0,
                3,
                circle,
            )?;
            set.0[0].bind_summon(
                0xf001,
                remote,
                OWNER,
                SummonOptions::equipment(2000),
                [34, 27],
                jump,
            )?;
            if let Some(jump) = jump
                && !remote
            {
                set.0[0].jump_out(pvf, jump, 0)?;
            }
        }
        let mut frames = left.publish(&mut world, &[OWNER], 0)?;
        let now = if circle { 5000 } else { 0 };
        if circle {
            let (p, data) = SummonCircleData::decode(&frames.remove(0).body)?;
            ensure!(right.receive_circle(OWNER, &p, data)?);
            ensure!(!right.receive_circle(OWNER, &p, data)?);
            for set in [&mut left, &mut right] {
                set.advance(now, &[OWNER])?;
            }
            frames = left.publish(&mut world, &[OWNER], now)?;
        }
        ensure!(right.0[0].waiting.is_none());
        let msg = frames.remove(0);
        let packet = SummonActorPacket::decode(msg.opcode, &msg.body)?;
        let mut bad = packet;
        bad.options.duration += 1;
        ensure!(!right.receive_creation(pvf, OWNER, bad, now)?);
        ensure!(!right.receive_creation(pvf, [0x111, 4], packet, now)?);
        ensure!(right.receive_creation(pvf, OWNER, packet, now)?);
        ensure!(!right.receive_creation(pvf, OWNER, packet, now)?);
        ensure!(left.0[0].network == right.0[0].network);
        ensure!(left.0[0].velocity() == right.0[0].velocity());
        ensure!(
            right
                .publish(&mut ObjectWorld::default(), &[OWNER], now)?
                .is_empty()
        );
        if circle {
            let id = DestroyObjectPacket::decode_body(&frames.remove(0).body)?.0;
            ensure!(right.remove_circle(OWNER, id) && !right.remove_circle(OWNER, id));
            ensure!(!right.occupied(id) && right.occupied(packet.identity));
            let request = SummonCommandPacket {
                target: packet.identity,
                controller: OWNER[1],
                command: SummonCommand::Attack(0),
            };
            let decoded = SummonCommandPacket::decode(&request.message().body)?;
            ensure!(!right.receive_command(pvf, OWNER, decoded, now)?);
            right.0[0].expect_command(OWNER, request.command);
            let forged = SummonCommandPacket {
                command: SummonCommand::Die(1),
                ..request
            };
            ensure!(!right.receive_command(pvf, OWNER, forged, now)?);
            ensure!(!right.receive_command(pvf, [0x111, 8], decoded, now)?);
            ensure!(right.receive_command(pvf, OWNER, decoded, now)?);
            ensure!(!right.receive_command(pvf, OWNER, decoded, now)?);
            let s = &mut right.0[0];
            s.waiting.as_mut().unwrap().set_paused(true, now)?;
            ensure!(s.receive_message(pvf, Message::Rise, now)?);
            ensure!(!s.waiting.as_ref().unwrap().is_paused());
            ensure!(!s.receive_message(pvf, Message::Move([1, 2, 3, 4]), now)?);
            ensure!(!s.receive_message(pvf, Message::Etc([1, 0, 1000]), now)?);
            s.expect_command(OWNER, forged.command);
            ensure!(right.receive_command(pvf, OWNER, forged, now)?);
            ensure!(right.0[0].dead && right.0[0].damage_boxes().is_empty());
            right.advance(now, &[OWNER])?;
            ensure!(!right.occupied(packet.identity));
        }
        ensure!(frames.is_empty());
        right.advance(now + 2000, &[OWNER])?;
        ensure!(right.0.is_empty());
        result.push([u32::from(msg.opcode), u32::from(packet.identity[0])]);
    }
    Ok(json!(result))
}
/// 用真实 1000 的 MOB 及动作表核对跳出、落地、攻击切换以及回收。
pub(super) fn probe(pvf: &Archive) -> Result<Value> {
    boundaries()?;
    let raw="[TRIGGER] [DO BEHAVIOR] [ME] 0 [/TRIGGER]
    [BEHAVIOR] [SUMMON MONSTER] [INDEX] 1000 [LEVEL] 50 [POS] 0 0 0 [JUMP OUT] -120 40 80 [LEFT] [UP] [/SUMMON MONSTER] [/BEHAVIOR]";
    let mut summons = Summons::default();
    let c = commands(raw, Event::Tick, 0)?;
    let [Command::Summon(spec)] = &c[..] else {
        anyhow::bail!("missing jump")
    };
    let mut rng = SeededRandom { seed: 1 };
    let source = Candidate {
        kind: Kind::Passive(0),
        network: None,
        key: Key::Passive(None, 1),
        ..member(0, 0)
    };
    let spawn = spec.clone().resolve(source, source, &mut rng)?;
    ensure!(!spawn.circle);
    let bytes = spawn.jump.unwrap().encode();
    ensure!(JumpOut::decode(&bytes[..7]).is_err());
    let jump = JumpOut::decode(&bytes)?;
    let mut bad = bytes;
    bad[6] = 3;
    ensure!(JumpOut::decode(&bad).is_err());
    let req = SummonRequest {
        owner: OWNER,
        target: [100, 80, 0],
        right: true,
        kind: spawn.kind,
        index: spawn.index,
        level: spawn.level,
        limit: 0,
        duration: 2000,
    };
    summons.create_at(pvf, req, 0, spawn.team, spawn.circle)?;
    summons.0[0].jump_out(pvf, jump, 0)?;
    let velocity = summons.0[0].velocity();
    ensure!(!summons.0[0].receive_message(pvf, Message::Attack(0), 0)?);
    summons.advance(100, &[OWNER])?;
    let pos = summons.0[0].position;
    summons.advance(1000, &[OWNER])?;
    ensure!(summons.0[0].velocity().is_none());
    ensure!(summons.0[0].receive_message(pvf, Message::Attack(0), 1000)?);
    let attack = summons.0[0].animation_path().to_owned();
    ensure!(!summons.0[0].receive_message(pvf, Message::Attack(0), 1001)?);
    ensure!(!summons.0[0].request_attack(pvf, Number::Fixed(-1), false, 1001)?);
    summons.advance(2000, &[OWNER])?;
    ensure!(summons.0.is_empty());
    Ok(
        json!({"commands":summon_commands()?,"wire":summon_bytes(jump)?,"peers":summon_peers(pvf,jump)?,"ptl":particle_inputs(pvf)?,"bytes":bytes,"velocity":velocity,"position":pos,"attack":attack,"colors":colors()?,"sounds":sound()?}),
    )
}
