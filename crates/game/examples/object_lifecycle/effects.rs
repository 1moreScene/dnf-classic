//! 使用真实 PVF 脚本和受体时钟验证 ACT 附加对象、位移与碰撞。
use super::*;
use dnf_game::{
    action::{Appendage, appendage::Appendages},
    character::{equipment_effects::StatusProjection, state::GravityMode},
    jobs::player::PlayerCharacter,
    passive_object::movement_contact,
    world::{CNRDMap, PassiveObjectCollision},
};
use dnf_pvf::passive_object::PassiveObjectDocument;

/// 未注册的 OBJ 按真实路径读取，无需替它指定其他对象的编号。
fn by_path(pvf: &Archive, name: &str) -> Result<Arc<ObjectDefinition>> {
    let path = format!("passiveobject/actionobject/monster/{name}.obj");
    let doc = PassiveObjectDocument::parse(&pvf.read(&path)?)?;
    Ok(ObjectDefinition::from_document(pvf, 0, path, doc)?.into())
}

/// 取出 ACT 实际发出的有目标命令，保留目标身份并让断言检查行为顺序。
pub(super) fn dispatch(
    raw: &[u8],
    source: Candidate,
    targets: &[Candidate],
    event: Event,
) -> Result<Vec<Command>> {
    let p = Program::compile(&ActionDocument::parse(raw)?)?;
    let subject = Subject {
        me: source,
        objects: targets,
        frame: if let Event::Frame(i) = event {
            i as i32
        } else {
            0
        },
        master: Some(Key::Character(OWNER)),
        hit: Some(targets[0].key),
        attacker: None,
        removed: None,
    };
    Ok(State::new(&p, 0).dispatch(
        &p,
        event,
        0,
        &mut Default::default(),
        &mut SeededRandom { seed: 0 },
        &subject,
    ))
}
/// 给定接收者只允许找到一个附加对象，避免空匹配和重复递交。
fn effect(commands: Vec<Command>, target: Candidate) -> Result<Appendage> {
    let mut found = vec![];
    for c in commands {
        if let Command::Directed(o, c) = c
            && o.key == target.key
            && let Command::Appendage(a) = *c
        {
            found.push(a);
        }
    }
    ensure!(found.len() == 1, "expected one appendage, got {found:?}");
    Ok(found.remove(0))
}
/// 实际变速与指定来源撤销。对同一能力的刷新不能清理另一项。
fn changes(pvf: &Archive, me: Candidate, target: Candidate) -> Result<Value> {
    let raw = pvf.read("passiveobject/actionobject/monster/tower_of_despair/action/reina01.act")?;
    let slow = effect(dispatch(&raw, me, &[target], Event::AttackSuccess)?, target)?;
    let mut a = Appendages::default();
    let mut projection = StatusProjection::default();
    let mut attr = dnf_game::character::attributes::CharacterAttributes::from_initial(
        &dnf_pvf::character::Document::for_job(pvf, 0)?.1,
    )?;
    let base = attr.integer("[move speed]")?;
    a.Append(me, slow.clone(), 0);
    a.Append(me, slow, 50);
    ensure!(a.changes().count() == 1);
    projection.sync(&mut attr, a.changes().cloned().collect())?;
    let changed = attr.integer("[move speed]")?;
    let raw=b"[TRIGGER] [WHICH] [CHARACTER] [DO BEHAVIOR] [CHECKUP OBJECT] 0 [/TRIGGER] [BEHAVIOR] [DELETE APPENDAGE] 10000 [move speed] [%] -50 [/DELETE APPENDAGE] [/BEHAVIOR]";
    let del = effect(dispatch(raw, me, &[target], Event::Tick)?, target)?;
    a.Append(
        Candidate {
            key: Key::Passive(Some(OWNER), 2),
            ..me
        },
        del.clone(),
        51,
    );
    ensure!(a.changes().count() == 1);
    a.Append(me, del, 52);
    projection.sync(&mut attr, a.changes().cloned().collect())?;
    let restored = attr.integer("[move speed]")?;
    let mob = monster(56024, 90);
    let raw = pvf.read(
        "passiveobject/actionobject/monster/dimensiongate/blackearth/michaela/action/drive1.act",
    )?;
    let change = effect(dispatch(&raw, me, &[mob], Event::Frame(1))?, mob)?;
    a.Append(me, change, 10);
    a.advance(mob, &[mob], 10009, |_| true);
    let kinds = a.changes().map(|c| c.kind).collect::<Vec<_>>();
    a.advance(mob, &[mob], 10010, |_| true);
    Ok(json!({"speed":[base,changed,restored],"kinds":kinds,"left":a.changes().count()}))
}

/// 8600 带小数的速度和 30 毫秒边界。固定锚点不跟着施加方移动。
fn pull(pvf: &Archive, me: Candidate, target: Candidate) -> Result<Value> {
    let raw = pvf.read("passiveobject/actionobject/monster/lizardman/action/dimension_01.act")?;
    let pull = effect(dispatch(&raw, me, &[target], Event::Frame(4))?, target)?;
    let mut a = Appendages::default();
    a.Append(me, pull.clone(), 0);
    a.Append(me, pull.clone(), 10);
    let scene = [
        Candidate {
            position: [-200, 0, 0],
            ..me
        },
        target,
    ];
    let mut points = vec![];
    for t in [39, 40, 70, 130, 1010, 1040] {
        points.push(
            a.advance(target, &scene, t, |p| {
                assert_eq!(p[2], target.position[2]);
                t != 70
            })
            .position,
        );
    }
    a.Append(me, pull, 1050);
    a.advance(target, &[], 1060, |_| true);
    ensure!(a.advance(target, &scene, 1100, |_| true).position.is_none());
    Ok(json!(points))
}

/// 真实疾病脚本先请求销毁，仍须给最后一次命中者派发效果。
fn disease(pvf: &Archive, me: Candidate, target: Candidate) -> Result<Value> {
    let raw = pvf.read("passiveobject/actionobject/monster/frenken/action/body.act")?;
    let commands = dispatch(&raw, me, &[target], Event::AttackSuccess)?;
    ensure!(matches!(commands.last(), Some(Command::Destroy)));
    let mut a = Appendages::default();
    a.Append(me, effect(commands, target)?, 0);
    let mut b = Appendages::default();
    let near = monster(42, 25);
    let scene = [target, me, near, member(2, 600)];
    let mut damage = 0;
    let mut transfers = vec![];
    let mut second = 0;
    for t in [0, 499, 500, 1000, 1001, 1501, 6000, 6001, 7000] {
        let update = a.advance(target, &scene, t, |_| true);
        damage += update.damage;
        for s in update.spread {
            ensure!(s.target == near.key);
            transfers.push(t);
            b.infect(s, t);
        }
        let result = b.advance(near, &scene, t, |_| true);
        ensure!(result.spread.is_empty());
        second += result.damage;
    }
    Ok(json!({"damage":damage,"transfers":transfers,"secondary":second}))
}

/// 核对同一个 33 在对端只安装一份状态，双方独立查询本帧 ACT。
fn network(pvf: &Archive) -> Result<Value> {
    let def = by_path(pvf, "dimensiongate/cosmofiend/gaunis/blackhole")?;
    let mut a = ObjectWorld::default();
    let mut b = ObjectWorld::default();
    let scene: Arc<[_]> = vec![member(0, 0), member(1, 40), monster(42, 60)].into();
    for (remote, w) in [(false, &mut a), (true, &mut b)] {
        w.install_scene(OWNER, remote, scene.clone());
        w.create_stationary(
            def.clone(),
            [125, 40, 0],
            true,
            1,
            0,
            (0xf000, remote.then_some(1)),
        )?;
        w.instances[0].receive_action_state(2, 0)?;
        w.advance(0, [0; 3], true)?;
    }
    let packets = a.take_messages();
    for p in &packets {
        ensure!(p.opcode == DO_BEHAVIOR);
        b.receive_behavior(&BehaviorPacket::decode_body(&p.body)?, 0)?;
    }
    for w in [&a, &b] {
        ensure!(
            w.directed
                .iter()
                .all(|(src, _, cmd)| src.position == [125, 40, 0]
                    && matches!(
                        cmd,
                        Command::Appendage(Appendage::Pull {
                            speed: [2, 2],
                            duration: 10000
                        })
                    ))
        );
    }
    Ok(json!([
        packets.len(),
        a.directed.len(),
        b.directed.len(),
        b.take_messages().len()
    ]))
}

/// 帧内加速曲线、朝向、MOVE ME、强制坐标无效时的 Z 和解除后的重力。
fn force(pvf: &Archive, me: Candidate, target: Candidate) -> Result<Value> {
    let mut w = ObjectWorld::default();
    w.install_scene(OWNER, false, vec![target, monster(42, 65)].into());
    w.create(
        ObjectDefinition::load(pvf, 8449)?.into(),
        [1., 2., 3.],
        true,
        0,
    )?;
    let follow = w.instances[0].position();
    let raw=b"[TRIGGER] [WHICH] [CHARACTER] [DO BEHAVIOR] [CHECKUP OBJECT] 0 [/TRIGGER] [BEHAVIOR] [SET ACTION] [HOLD] [NOW] [SET POS FORCE] [X START] 10 [X END] 110 [Z END] 40 [USE MY BASEPOS] [USE MY DIRECTION] [MOVE ACCELATE] [/SET POS FORCE] [/BEHAVIOR]";
    let commands = dispatch(raw, me, &[target, member(1, 40)], Event::Tick)?;
    ensure!(
        commands
            .iter()
            .filter(|c| matches!(c, Command::ClearForce))
            .count()
            == 1
    );
    let mut points = vec![];
    for c in commands {
        if let Command::Directed(o, cmd) = c
            && let Command::Force(f) = *cmd
        {
            let bind = f.bind(o.key, &mut SeededRandom { seed: 0 });
            points.push(bind.position(me, o, 50, 100));
        }
    }
    let mut player = PlayerCharacter::load_job(pvf, 0, [180., 60., 0.], 0, 0, 1, 0)?;
    let r = &mut player.runtime;
    r.network_identity = Some(OWNER);
    let map = CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![vec![[0; 14]; 10]],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    let block =
        PassiveObjectCollision::new([110, 60, 0], Some([80, 15]), Some("[do not pass]"), None)
            .unwrap();
    r.apply_forced_position(Some([110, 60, 15]), &map, &[block])?;
    let blocked = r.position();
    ensure!(r.action.gravity_mode == GravityMode::Explicit);
    r.apply_forced_position(Some([130, 60, 31]), &map, &[])?;
    let moved = r.position();
    r.apply_forced_position(None, &map, &[])?;
    ensure!(r.action.gravity_mode == GravityMode::Fixed);
    r.controlling = false;
    r.apply_forced_position(Some([10, 10, 10]), &map, &[])?;
    ensure!(r.position() == moved);
    r.controlling = true;
    ensure!(r.update_object_hold(true, false, None));
    player.apply_local_notifications()?;
    ensure!(player.runtime.action.state.native_code() == 9);
    ensure!(!player.runtime.update_object_hold(true, false, None));
    ensure!(player.runtime.update_object_hold(false, false, None));
    ensure!(player.runtime.pending_request().unwrap().arguments[1..] == [1, 1, 0, 0]);
    player.apply_local_notifications()?;
    ensure!(player.runtime.action.state.native_code() == 4);
    ensure!(
        player
            .runtime
            .update_object_hold(false, false, Some([4, 1, 1, 100, 300]))
    );
    player.apply_local_notifications()?;
    ensure!(player.runtime.action.state.native_code() == 4);
    let r = &mut player.runtime;
    r.assign_hp(r.attributes.integer("[hp max]")?, true);
    let hp = r.hp.value;
    r.appendages.Append(
        me,
        Appendage::Disease {
            duration: 6000,
            radius: 100,
            damage: 50,
            delay: 1000,
        },
        0,
    );
    r.advance_appendages(target, &[target], 500, &map, &[])?;
    ensure!(r.hp.value == hp - 25);
    r.controlling = false;
    r.advance_appendages(target, &[target], 1000, &map, &[])?;
    ensure!(r.hp.value == hp - 25);
    r.clear_object_effects()?;
    let raw =
        pvf.read("passiveobject/actionobject/act8/monster/mermadia/action/mind_control_octo.act")?;
    let mind = effect(dispatch(&raw, me, &[target], Event::Damage)?, target)?;
    ensure!(matches!(mind, Appendage::MindControl([60, 500, 1])));
    r.controlling = true;
    ensure!(r.attach_object_appendage(pvf, me, mind.clone(), 1200)?);
    let visual = r.appendages.layers().next().unwrap();
    ensure!(visual.path.ends_with("/mindcontrol.ani") && visual.animation.frame.is_some());
    use dnf_game::character::runtime_resources::ActionOutput;
    ensure!(
        matches!(r.resources.outputs.last(),Some(ActionOutput::StatusLoop(tag,0)) if tag=="CHANGE_MIND")
    );
    r.advance_appendages(target, &[target], 1201, &map, &[])?;
    ensure!(r.appendages.layers().next().is_none());
    ensure!(matches!(
        r.resources.outputs.last(),
        Some(ActionOutput::StopSoundGroup(0))
    ));
    // 远端也可能在期限到达前换房。第一次清理必须停止声音，重复清理不得误停后续声组。
    r.controlling = false;
    ensure!(!r.attach_object_appendage(pvf, me, mind, 1300)?);
    let sent = r.resources.outputs.len();
    r.clear_object_effects()?;
    r.clear_object_effects()?;
    ensure!(r.appendages.layers().next().is_none());
    ensure!(matches!(
        &r.resources.outputs[sent..],
        [ActionOutput::StopSoundGroup(0)]
    ));
    Ok(json!({"follow":follow,"points":points,"blocked":blocked,"moved":moved}))
}

/// 普通受击门不影响脚本回调。未登记的 RedOilFlask 以原路径在地面触发一次 9151。
fn collision(pvf: &Archive) -> Result<Value> {
    let mut w = ObjectWorld::default();
    w.install_scene(OWNER, false, vec![member(0, 10)].into());
    w.create(
        by_path(pvf, "riding/rtx_redoilflask1")?,
        [80., 70., 3.],
        true,
        0,
    )?;
    w.instances[0].motion.velocity[2] = -200.;
    w.advance(30, [0; 3], true)?;
    let created = w
        .outputs
        .iter()
        .filter_map(|(_, _, _, c)| {
            if let Command::Create(p) = c {
                Some(p.index)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let mut a = ObjectWorld::default();
    a.install_scene(OWNER, false, vec![member(0, 10)].into());
    a.create(
        ObjectDefinition::load(pvf, 273)?.into(),
        [80., 70., 0.],
        true,
        0,
    )?;
    let key = a.instances[0].candidate().key;
    let mut flags = vec![];
    for on in [Some(false), None, Some(true)] {
        a.apply_to_object(key, Command::DamageBox(on), 0)?;
        flags.push(a.instances[0].damage_box_enabled);
    }
    // +539 默认为零，空地形没有中心边界墙。实际虚拟移动区域和动态障碍物分别检查。
    let map = CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![vec![[0; 14]; 10]],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    let mut wall = ObjectWorld::default();
    wall.create(
        by_path(pvf, "riding/rtx_redoilflask1")?,
        [4., 60., 1.],
        true,
        0,
    )?;
    wall.instances[0].motion.velocity[0] = -100.;
    wall.advance_on_map(100, [0; 3], true, Some(&map))?;
    ensure!(wall.instances.len() == 1 && wall.instances[0].position() == [-6, 60, 1] && wall.outputs.is_empty());
    let wall_map = CNRDMap { virtual_movable_area: vec![[0, 0, 224, 120]], ..map.clone() };
    let mut wall = ObjectWorld::default();
    wall.create(by_path(pvf, "riding/rtx_redoilflask1")?, [4., 60., 1.], true, 0)?;
    wall.instances[0].motion.velocity[0] = -100.;
    wall.advance_on_map(100, [0; 3], true, Some(&wall_map))?;
    ensure!(
        wall.instances.is_empty()
            && wall.outputs.iter().any(
                |(_, pos, _, cmd)| matches!(cmd,Command::Create(c) if c.index==9151) && pos[0] == 0
            ),
        "燃烧瓶撞墙实例坐标 {:?}，输出 {:?}",
        wall.instances.iter().map(|o| o.position()).collect::<Vec<_>>(),
        wall.outputs
    );
    for vanish in [false, true] {
        let mut obstacle = ObjectWorld::default();
        obstacle.install_scene(OWNER, false, vec![member(0, 150)].into());
        let mut def = ObjectDefinition::load(pvf, 273)?;
        if !vanish {
            def.document.vanish_on_collision = Some(false);
        }
        obstacle.create(def.into(), [50., 60., 0.], true, 0)?;
        obstacle.install_bodies(
            vec![dnf_game::passive_object::MovementBody {
                key: Key::Character(OWNER),
                foot: dnf_game::world::CollisionFootprint {
                    position: [150, 60, 0],
                    width: 40,
                    depth: 10,
                    team: 0,
                    bounded_by_map: true,
                },
                pass: None,
                passage: Default::default(),
                damage: vec![],
            }]
            .into(),
        );
        obstacle.instances[0].motion.velocity[0] = 1000.;
        obstacle.advance_on_map(100, [0; 3], true, Some(&map))?;
        if vanish {
            ensure!(obstacle.instances.is_empty());
        } else {
            ensure!(obstacle.instances[0].position()[0] == 89);
        }
    }
    let atk = [[3, -5, 0, 11, 10, 10], [3, -1, 25, 4, 2, 8]];
    let hurt = [[0, 0, 12, 1, 1, 30]];
    let contact = movement_contact(&atk, [80, 10, 3], false, &hurt, 0).unwrap();
    ensure!(
        movement_contact(&atk, [80, 10, 3], true, &[], 0).is_none()
            && movement_contact(&atk, [80, 10, 3], true, &hurt, 25).is_none()
    );
    Ok(json!({"created":created,"left":w.instances.len(),"flags":flags,"contact":contact}))
}

/// 一次打开原归档，按不同路径分别给出可比较结果。
pub(super) fn probe(pvf: &Archive) -> Result<Value> {
    let me = Candidate {
        key: Key::Passive(Some(OWNER), 1),
        kind: Kind::Passive(0),
        network: Some([0xf000, 1]),
        position: [120, 40, 5],
        right: false,
        ..member(0, 0)
    };
    let target = Candidate {
        position: [10, 20, 7],
        ..member(0, 10)
    };
    Ok(
        json!({"changes":changes(pvf,me,target)?,"pull":pull(pvf,me,target)?,"disease":disease(pvf,me,target)?,
        "force":force(pvf,me,target)?,"network":network(pvf)?,"collision":collision(pvf)?}),
    )
}
