//! 现有三种受体的空间判定、跨动作触发器、移除通知和创建归属。
use super::*;
use dnf_game::action::Number;
use dnf_pvf::passive_object::PassiveObjectDocument;

/// 直接从本次 PVF 装入不在注册表的真实对象。
fn object(pvf: &Archive, name: &str) -> Result<Arc<ObjectDefinition>> {
    let path = format!("passiveobject/actionobject/{name}.obj");
    let d = PassiveObjectDocument::parse(&pvf.read(&path)?)?;
    Ok(ObjectDefinition::from_document(pvf, 0, path, d)?.into())
}

/// 真实门的 WHICH CHARACTER 和 CHECK DISTANCE 独立。后者扫描全场而且不读 Z。
fn nearby(pvf: &Archive) -> Result<Value> {
    let script = pvf.read("passiveobject/actionobject/map/suspicion/action/coalmine_gate.act")?;
    let mut me = member(0, 0);
    me.key = Key::Passive(Some(OWNER), 3);
    me.network = None;
    me.kind = Kind::Passive(0);
    let mut results = vec![];
    for (x, y, team, alive, confused) in [
        (100, 100, 100, true, false),
        (0, 101, 100, true, false),
        (101, 1, 100, true, false),
        (-100, -100, 100, true, false),
        (0, 0, 200, true, false),
        (0, 0, 0, true, false),
        (0, 0, 100, false, false),
        (0, 0, 0, true, true),
    ] {
        let mut mob = monster(41, x);
        mob.position = [x, y, 800];
        mob.team = Some(team);
        mob.alive = alive;
        let mut owner = member(0, 1500);
        owner.confused = confused;
        let out = effects::dispatch(&script, me, &[owner, mob], Event::Tick)?;
        results.push(
            out.iter()
                .any(|c| matches!(c, Command::SetAction(ActionTarget::Custom(0)))),
        );
    }
    let mut w = ObjectWorld::default();
    // 原地图门由 51FC50 建立，不从场景首个角色继承队伍。
    w.install_map_scene(vec![member(0, 200)].into());
    w.create(
        object(pvf, "map/suspicion/coalmine_gate")?,
        [0.; 3],
        true,
        0,
    )?;
    ensure!(w.instances[0].action_pair()? == [0, 0]);
    w.install_map_scene(vec![member(0, 100)].into());
    w.advance(1, [0; 3], true)?;
    ensure!(w.instances[0].action_pair()? == [10, 0], "煤矿门动作 {:?}，来源 {:?}",
        w.instances[0].action_pair()?, w.instances[0].candidate());
    Ok(json!(results))
}

/// 行为中的转向不能替代后面的牵引。目标缺失、同 X 和位于右侧各自检查。
fn direction(pvf: &Archive) -> Result<Value> {
    let def = object(pvf, "act8/monster/crokhan/replexcolumn1")?;
    let mut results = vec![];
    for dest in [None, Some(50), Some(80)] {
        let mut w = ObjectWorld::default();
        let mut mob = monster(61192, 50);
        mob.ai_target = dest.map(|_| Key::Character(OWNER));
        w.install_scene(
            OWNER,
            false,
            vec![member(0, dest.unwrap_or(90)), mob].into(),
        );
        w.create(def.clone(), [23., 0., 0.], true, 0)?;
        w.instances[0].receive_action_state(2, 0)?;
        w.advance(1, [0; 3], true)?;
        ensure!(
            w.directed
                .iter()
                .any(|(_, o, c)| o.key == mob.key && matches!(c, Command::Appendage(_)))
        );
        results.push(w.directed.iter().find_map(|(_, _, c)| {
            if let Command::Direction(v) = c {
                *v
            } else {
                None
            }
        }));
    }
    Ok(json!(results))
}

/// 由入场动作设置自定义槽位开关。以原查验者读取有槽与空槽，确保编号和开关属于目标实例。
fn triggers(pvf: &Archive) -> Result<Value> {
    let path = "passiveobject/actionobject/map/dimentiongate/cosmofiend/autotile_normal.obj";
    let checker = object(
        pvf,
        "monster/dimensiongate/cosmofiend/gaunis/destroy_checker",
    )?;
    let mut result = vec![];
    for filled in [false, true] {
        let mut doc = PassiveObjectDocument::parse(&pvf.read(path)?)?;
        // 用同一目录下的已有 ACT 构造 14135 的查询条件，原 PVF 的登记表没有 14135。
        doc.actions.resize(6, String::new());
        if filled {
            doc.actions[4] = doc.actions[0].clone()
        }
        doc.actions[5] = doc.actions[0].clone();
        let def = ObjectDefinition::from_document(pvf, 14135, path.to_string(), doc)?;
        let mut w = ObjectWorld::default();
        w.install_scene(OWNER, false, vec![member(0, 0)].into());
        w.create(def.into(), [0.; 3], true, 0)?;
        w.create(checker.clone(), [0.; 3], true, 0)?;
        w.advance(1, [0; 3], true)?;
        result.push(w.instances[0].action_pair()?);
    }
    // RESET 仅重置次数。当前 ACT 的查询读到上一条行为写入的 OFF。
    let raw=b"[TRIGGER] [DO BEHAVIOR] [ME] 0 [/TRIGGER] [BEHAVIOR] [TRIGGER] 0 [OFF] [TRIGGER] 0 [RESET] [/BEHAVIOR] [TRIGGER] [TRIGGER CHECK] 0 [OFF] [DO BEHAVIOR] [ME] 1 [/TRIGGER] [BEHAVIOR] [SET HP] 33 [/BEHAVIOR]";
    let out = effects::dispatch(raw, member(0, 0), &[member(1, 0)], Event::Tick)?;
    ensure!(
        out.iter()
            .any(|c| matches!(c, Command::SetHp(Number::Fixed(33))))
    );
    Ok(json!(result))
}

/// 真实 8441 在最后一个 8440 消失时销毁。石像检查离场召唤物的编号并在其坐标创建 8596。
fn removal(pvf: &Archive) -> Result<Value> {
    let mut w = ObjectWorld::default();
    w.install_scene(OWNER, false, vec![member(0, 0)].into());
    for n in [8440, 8440, 8441] {
        w.create(
            ObjectDefinition::load(pvf, n)?.into(),
            [50., 30., 0.],
            true,
            0,
        )?;
    }
    w.instances[0].destroy()?;
    w.advance(1, [0; 3], true)?;
    ensure!(w.instances.iter().any(|o| o.definition.index == 8441));
    w.instances[0].destroy()?;
    w.advance(2, [0; 3], true)?;
    ensure!(w.instances.iter().all(|o| o.definition.index != 8441));
    let mut v = ObjectWorld::default();
    let mut mob = monster(61131, 151);
    mob.position = [151, 74, 20];
    v.install_scene(OWNER, false, vec![member(0, 0), mob, monster(77, 0)].into());
    v.create(
        object(pvf, "monster/lizardman/lizard_stonebody3")?,
        [0.; 3],
        true,
        0,
    )?;
    for now in [1, 2] {
        v.install_scene(OWNER, false, vec![member(0, 0)].into());
        v.advance(now, [0; 3], true)?;
    }
    let spawned = v
        .outputs
        .iter()
        .filter_map(|(_, _, _, c)| match c {
            Command::Create(c) => Some((c.index, c.position)),
            _ => None,
        })
        .collect::<Vec<_>>();
    Ok(json!(spawned))
}

/// 在两个对象世界执行同一 ACT 子创建。归属角色与控制端网络号分离，重复创建必须拒绝。
fn parent(pvf: &Archive, direction: &str, particle: &str) -> Result<Value> {
    let mut a = ObjectWorld::default();
    let mut b = ObjectWorld::default();
    let mut actor = member(1, 31);
    actor.team = Some(7);
    let raw = format!(
        "[TRIGGER] [DO BEHAVIOR] [ME] 0 [/TRIGGER] [BEHAVIOR] [CREATE PASSIVEOBJECT] [INDEX] 30389 [PARTICLE FILENAME] `{particle}` [LEVEL] 0 [POS] 7 0 0 [FIX DIRECTION] [{direction}] [USE TARGET TEAM] [/CREATE PASSIVEOBJECT] [/BEHAVIOR]"
    );
    for (world, remote) in [(&mut a, false), (&mut b, true)] {
        world.install_scene(OWNER, remote, vec![member(0, 0), actor].into());
        world.create_stationary(
            ObjectDefinition::load(pvf, 273)?.into(),
            [50, 40, 0],
            true,
            0,
            0,
            (0xf000, Some(4)),
        )?;
        let me = world.instances[0].candidate();
        let cmd = effects::dispatch(raw.as_bytes(), me, &[actor], Event::Tick)?
            .into_iter()
            .find(|c| matches!(c, Command::Create(_)))
            .unwrap();
        world.apply_to_object(me.key, Command::Directed(actor, Box::new(cmd)), 0)?;
        world.advance(1, [0; 3], true)?;
    }
    ParticleScene::default().advance(pvf, &mut a, 1)?;
    let message = a
        .take_messages()
        .into_iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .unwrap();
    if !particle.is_empty() {
        let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body)?;
        for n in 0..message.body.len() {
            ensure!(
                PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body[..n])
                    .is_err()
            );
        }
        ensure!(PassiveObjectPacket::decode_body(&message.body).is_err());
        let mut bad = p.clone();
        bad.motion.second[0][1] += 1;
        ensure!(!b.receive_moving_child(pvf, &bad, 1)?);
        let mut wrong = p.clone();
        wrong.identity[0] += 1;
        ensure!(!b.receive_moving_child(pvf, &wrong, 1)?);
        ensure!(b.receive_moving_child(pvf, &p, 1)?);
        ensure!(!b.receive_moving_child(pvf, &p, 1)?);
        ensure!(
            a.instances.last().unwrap().motion.right == b.instances.last().unwrap().motion.right
        );
        ensure!(
            a.instances.last().unwrap().local_identity()
                == b.instances.last().unwrap().local_identity()
        );
        for now in [11, 21] {
            a.advance(now, [0; 3], true)?;
            b.advance(now, [0; 3], true)?;
            ensure!(
                a.instances.last().unwrap().position() == b.instances.last().unwrap().position()
            );
        }
        return Ok(json!(message.body));
    }
    let p = StationaryObjectPacket::<0>::decode_body(&message.body)?;
    ensure!(b.awaits_child(&p));
    let mut invalid_direction = message.body.clone();
    invalid_direction[22] = 2;
    ensure!(StationaryObjectPacket::<0>::decode_body(&invalid_direction).is_err());
    let mut wrong = p.clone();
    wrong.direction = (!p.direction.initial_right()).into();
    ensure!(!b.awaits_child(&wrong));
    let mut invalid = p.clone();
    invalid.identity[0] += 1;
    ensure!(!b.awaits_child(&invalid));
    ensure!(b.receive_child(pvf, &p, 1)? && !b.receive_child(pvf, &p, 1)?);
    let teams = [
        a.instances.last().unwrap().candidate().team,
        b.instances.last().unwrap().candidate().team,
    ];
    let key = a.instances[0].candidate().key;
    a.apply_to_object(key, Command::SetHp(Number::Fixed(-10)), 1)?;
    ensure!(a.instances[0].hp == Some(-10) && !a.instances[0].dead);
    Ok(json!([
        p.owner,
        p.identity[0],
        p.position,
        teams,
        message.body[22],
        a.instances.last().unwrap().candidate().right,
        b.instances.last().unwrap().candidate().right
    ]))
}

/// 30389 取首帧实际攻击框。已记录的同一角色不再发生移动碰撞命中，换人不受影响。
fn hit_history(pvf: &Archive) -> Result<Value> {
    use dnf_game::{
        combat::hit_history::HitHistory, passive_object::MovementBody, world::CollisionFootprint,
    };
    let mut hits = vec![];
    for previous in [None, Some(0), Some(1)] {
        let mut w = ObjectWorld::default();
        let other = member(0, 60);
        w.install_scene(OWNER, false, vec![other].into());
        let mut d = ObjectDefinition::load(pvf, 30389)?;
        d.document.pass_type = Some("[do not pass]".into());
        w.create(d.into(), [40., 0., 1.], true, 0)?;
        let object = &mut w.instances[0];
        if let Some(seat) = previous {
            object
                .history
                .objects
                .insert(HitHistory::party_target(member(seat, 0).network.unwrap()));
        }
        object.motion.velocity[0] = 1000.;
        w.install_bodies(
            vec![MovementBody {
                key: other.key,
                foot: CollisionFootprint {
                    position: other.position,
                    width: 10,
                    depth: 10,
                    team: 0,
                    bounded_by_map: true,
                },
                pass: None,
                passage: Default::default(),
                damage: vec![[0, 0, 0, 10, 10, 90]],
            }]
            .into(),
        );
        w.advance(30, [0; 3], true)?;
        hits.push(
            w.instances
                .iter_mut()
                .map(|o| o.take_append_hits().len())
                .sum::<usize>(),
        );
        for o in &mut w.instances {
            o.finish_move_collision()?;
            ensure!(o.dead);
        }
    }
    Ok(json!(hits))
}

/// 通过装备原点发出运动块，接收端核对声明、归属和 PTL。
fn equipment_particle(pvf: &Archive) -> Result<Value> {
    let mut a = ObjectWorld::default();
    let mut b = ObjectWorld::default();
    a.install_scene(OWNER, false, vec![member(0, 99)].into());
    b.install_scene(OWNER, true, vec![member(0, 99)].into());
    let mut effect = PassiveObjectEffect {
        index: 30389,
        level: 7,
        mode: 0,
        offset: [25, -3, 30],
        particle: "manaexplosionparticle1.ptl".into(),
    };
    a.create_equipment_particle(pvf, &effect, [99, 8, 0], false, 0, Some((OWNER, 0xf000)))?;
    let packet = a.take_messages().remove(0);
    let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&packet.body)?;
    effect.level += 1;
    ensure!(!b.receive_equipment_particle(pvf, &p, &effect, 0)?);
    effect.level -= 1;
    ensure!(b.receive_equipment_particle(pvf, &p, &effect, 0)?);
    ensure!(!b.receive_equipment_particle(pvf, &p, &effect, 0)?);
    Ok(json!([
        b.instances[0].position(),
        p.motion.life,
        p.motion.alpha
    ]))
}

/// 用满三个轴和所有取值宽度，供原版 93CFE0 独立编码比较。
fn axes() -> Result<Value> {
    let p = PassiveObjectPacket {
        secondary: [u16::MAX, 0],
        owner: OWNER,
        identity: [0xf000, 72],
        index: 30389,
        parameter: -3,
        data: vec![],
        motion: ParticleMovement {
            position: [-1, 2, 3],
            right: true,
            axes: [3, 1, 2],
            first: [[-2, 3], [4, 5], [6, 7]],
            second: [[8, 9], [10, 11], [12, 13]],
            changing_term: 500,
            changing_type: 2,
            gravity: -20,
            rotation: [-45, 90, -1],
            life: 3200,
            landing: 3,
            alpha: [35, 90],
        },
    };
    let bytes = p.encode_particle()?;
    ensure!(PassiveObjectPacket::<ParticleMovement>::decode_particle(&bytes)? == p);
    Ok(json!(bytes))
}

/// 汇总每个检查的原始结果，交给 Python 独立比较。
pub(super) fn probe(pvf: &Archive) -> Result<Value> {
    let parents = ["LEFT", "RIGHT", "NEUTRAL", "RANDOM"]
        .map(|d| parent(pvf, d, ""))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"nearby":nearby(pvf)?,"direction":direction(pvf)?,"triggers":triggers(pvf)?,
        "removal":removal(pvf)?,"parent":parents,"moving":parent(pvf,"RANDOM","../../actionobject/monster/chiefsars/particle/soul_destroy.ptl")?,
         "equipment":equipment_particle(pvf)?,"axes":axes()?,"hits":hit_history(pvf)?}),
    )
}
