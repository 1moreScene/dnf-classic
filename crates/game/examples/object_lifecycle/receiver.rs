//! 对照 AE5320 的攻击属性、AFDB50 的受体，以及二进制动画的播放器结束位置。
use super::*;
use dnf_game::{animation::AnimationClip, attack::AttackInfo};
use dnf_pvf::ani::Animation;

/// 同一份脚本保留真实的触发器和行为，只变更攻击者的类型与元素。
fn gates(source: Candidate, attacker: Candidate) -> Result<Vec<bool>> {
    let mut out = Vec::new();
    for name in [
        "FIRE", "WATER", "DARK", "LIGHT", "NONE", "PHYSICAL", "MAGICAL", "ABSOLUTE",
    ] {
        let script = format!(
            "[TRIGGER] [ON DAMAGE] [IS {name} DAMAGE] [DO BEHAVIOR] [ME] 0 [/TRIGGER] [BEHAVIOR] [DESTROY] [/BEHAVIOR]"
        );
        let p = Program::compile(&ActionDocument::parse(script.as_bytes())?)?;
        let s = Subject {
            me: source,
            objects: &[attacker],
            frame: 0,
            master: None,
            attacker: Some(attacker.key),
            hit: None,
            removed: None,
        };
        let commands = State::new(&p, 0).dispatch(
            &p,
            Event::Damage,
            0,
            &mut Default::default(),
            &mut SeededRandom { seed: 0 },
            &s,
        );
        out.push(commands.iter().any(|c| matches!(c, Command::Destroy)));
    }
    Ok(out)
}

/// RedOil.act 先创建后销毁。检查不含火的来袭与混合元素，并保持攻击者和受体分离。
fn oil(pvf: &Archive) -> Result<Value> {
    let path = "passiveobject/actionobject/throwitem/redoilboom.obj";
    let doc = dnf_pvf::passive_object::PassiveObjectDocument::parse(&pvf.read(path)?)?;
    let def = Arc::new(ObjectDefinition::from_document(pvf, 0, path.into(), doc)?);
    let mut rows = vec![];
    for (kind, elements) in [
        (1, Some(vec![0, 2])),
        (2, Some(vec![])),
        (0, Some(vec![1, 3])),
        (0, None),
    ] {
        let mut owner = member(0, 0);
        if let Some(elements) = elements {
            owner.attack = Some(
                (&AttackInfo {
                    attack_type: kind,
                    elemental_properties: elements.into_iter().collect(),
                    ..Default::default()
                })
                    .into(),
            );
        }
        let mut w = ObjectWorld::default();
        w.install_scene(OWNER, false, vec![owner].into());
        w.create(def.clone(), [30., 40., 0.], true, 0)?;
        let gate = gates(w.instances[0].candidate(), owner)?;
        w.instances[0].damage_from(owner.key, 1, true, 1)?;
        w.advance(1, [0; 3], true)?;
        let created: Vec<_> = w
            .outputs
            .iter()
            .filter_map(|(_, _, _, cmd)| match cmd {
                Command::Create(c) => Some(c.index),
                _ => None,
            })
            .collect();
        rows.push(json!([gate, created, w.instances.len()]));
    }
    Ok(json!(rows))
}

/// 空 AI 目标不能回退到刚命中的角色。已知 AI 目标与受击者刻意使用不同身份。
fn targets(pvf: &Archive) -> Result<Value> {
    let source = Candidate {
        key: Key::Passive(Some(OWNER), 10),
        kind: Kind::Passive(48076),
        network: Some([0xf000, 10]),
        ..member(0, 0)
    };
    let players = [member(0, 21), member(1, 30)];
    let web = pvf.read("passiveobject/actionobject/common/action/throwweb.act")?;
    ensure!(effects::dispatch(&web, source, &players, Event::AttackSuccess)?.is_empty());
    let mut mob = monster(61407, 80);
    mob.ai_target = Some(players[1].key);
    let out = effects::dispatch(&web, mob, &players, Event::AttackSuccess)?;
    let [Command::Directed(target, action)] = out.as_slice() else {
        anyhow::bail!("missing targeted status {out:?}")
    };
    ensure!(target.key == players[1].key);
    let Command::ActiveStatus(slot) = action.as_ref() else {
        anyhow::bail!("expected ACT status")
    };
    let script = pvf.read("passiveobject/actionobject/common/action/goblin_arrow2_atk.act")?;
    let p = Program::compile(&ActionDocument::parse(&script)?)?;
    for has_target in [false, true] {
        let mut state = State::new(&p, 0);
        mob.ai_target = has_target.then_some(players[1].key);
        let s = Subject {
            me: source,
            objects: &[players[0], players[1], mob],
            frame: 0,
            master: None,
            attacker: None,
            hit: Some(players[0].key),
            removed: None,
        };
        let mut rng = SeededRandom { seed: 0 };
        for event in [Event::Frame(0), Event::Tick] {
            let commands = state.dispatch(&p, event, 0, &mut Default::default(), &mut rng, &s);
            if event == Event::Tick {
                ensure!(commands.iter().any(|c|matches!(c,Command::Directed(o,c) if o.key==players[1].key && matches!(c.as_ref(),Command::Create(create) if create.index==8479)))==has_target,"saved AI target {commands:?}");
            }
        }
    }
    // 不带选择器的 SAVE 取当时集合首项，后续重新选择时不覆盖已发行为。
    let mixed=b"[TRIGGER] [WHICH] [PARTY TARGET] 1 0 [SAVE TARGET OBJECT] 0 [DO BEHAVIOR] [CHECKUP OBJECT] 0 [WHICH] [ME] [DO BEHAVIOR] [LOAD TARGET] 0 0 [WHICH] [PARTY TARGET] 0 0 [DO BEHAVIOR] [CHECKUP OBJECT] 0 [/TRIGGER] [BEHAVIOR] [RESTORE] [HP] 2 [%] [/BEHAVIOR]";
    let out = effects::dispatch(mixed, source, &players, Event::Tick)?;
    let chosen: Vec<_> = out
        .iter()
        .filter_map(|c| {
            if let Command::Notify(_, _, ids) = c {
                Some(ids[0])
            } else {
                None
            }
        })
        .collect();
    Ok(json!([
        [slot.probability, slot.level, slot.duration],
        chosen
    ]))
}

/// 严格归档保留诊断，二进制时钟只消费声明的帧，不把尾字节当作循环次数的高位。
fn animation(pvf: &Archive) -> Result<Value> {
    let raw=pvf.read("passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/animation/start_pointmark.ani")?;
    ensure!(Animation::parse(&raw).is_err());
    let parsed = Animation::parse_for_playback(&raw)?;
    let clip = AnimationClip::from_animation(&parsed)?;
    let prefix = parsed.to_bytes()?;
    ensure!(raw.starts_with(&prefix));
    ensure!(Animation::parse_for_playback(&prefix[..prefix.len() - 1]).is_err());
    Ok(json!([
        raw.len() - prefix.len(),
        clip.frames.last().unwrap().loop_repetitions
    ]))
}

/// AFF793 以 X 坐标判断，保留与标志值不同的候选，检查两种朝向和重合边界。
fn positions() -> Result<Value> {
    let mut results = vec![];
    for mode in ["FRONT", "BACK"] {
        let script = format!(
            "[TRIGGER] [WHICH] [MONSTER] [CHECKUP] [IS INDEX] 61407 [/INDEX] [IS {mode}POS] [/CHECKUP] [DO BEHAVIOR] [CHECKUP OBJECT] 0 [/TRIGGER] [BEHAVIOR] [RESTORE] [HP] 2 [%] [/BEHAVIOR]"
        );
        for right in [true, false] {
            let mut source = member(0, 100);
            source.right = right;
            let mut row = vec![];
            for x in [99, 100, 101] {
                let commands = effects::dispatch(
                    script.as_bytes(),
                    source,
                    &[monster(61407, x), monster(100, 99)],
                    Event::Tick,
                )?;
                ensure!(
                    !commands
                        .iter()
                        .any(|c| matches!(c,Command::Directed(t,_) if t.key==Key::Summon(100)))
                );
                row.push(!commands.is_empty());
            }
            results.push(row);
        }
    }
    Ok(json!(results))
}

/// 对照原版的六种浮点关系。用真实卡片 ACT 和速度消费者检查上升、下降和停下。
fn speeds(pvf: &Archive) -> Result<Value> {
    let mut rows = vec![];
    for (i, op) in ["=", ">", "<", ">=", "<=", "!="].into_iter().enumerate() {
        let axis = ["X", "Y", "Z"][i % 3];
        let script = format!(
            "[TRIGGER] [{axis}SPEED] [{op}] 0 [DO BEHAVIOR] [ME] 0 [/TRIGGER] [BEHAVIOR] [DESTROY] [/BEHAVIOR]"
        );
        let mut row = vec![];
        for speed in [-0.25, 0., 0.25] {
            let mut source = member(0, 100);
            let mut v = [0.; 3];
            v[i % 3] = speed;
            source.velocity = Some(v);
            row.push(
                effects::dispatch(script.as_bytes(), source, &[member(1, 0)], Event::Tick)?
                    .iter()
                    .any(|c| matches!(c, Command::Destroy)),
            );
        }
        rows.push(row);
    }
    let path = "passiveobject/actionobject/monster/silkhatcard_over.obj";
    let doc = dnf_pvf::passive_object::PassiveObjectDocument::parse(&pvf.read(path)?)?;
    let def = ObjectDefinition::from_document(pvf, 0, path.into(), doc)?;
    let mut w = ObjectWorld::default();
    w.create(def.into(), [0., 0., 80.], true, 0)?;
    let mut trace = vec![w.instances[0].motion.velocity[2]];
    for now in (10..=800).step_by(10) {
        w.advance(now, [0; 3], true)?;
        let v = w.instances[0].motion.velocity[2];
        if trace.last() != Some(&v) {
            trace.push(v);
        }
        if trace.len() >= 3 {
            break;
        }
    }
    Ok(json!([rows, trace]))
}

/// 把脚本消费与同映像分支的比较材料交给 Python。
pub(super) fn probe(pvf: &Archive) -> Result<Value> {
    Ok(
        json!({"speeds":speeds(pvf)?,"positions":positions()?,"oil":oil(pvf)?,"targets":targets(pvf)?,"animation":animation(pvf)?}),
    )
}
