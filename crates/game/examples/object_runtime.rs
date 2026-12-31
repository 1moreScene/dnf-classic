//! 用同一运行时遍历真实声明并实际创建、推进独立对象。
use anyhow::{Context, Result};
use dnf_game::{
    action::Program,
    passive_object::{ObjectDefinition, ObjectWorld, PassiveObject},
};
use dnf_pvf::{
    Archive, KeyMaterial, action::ActionDocument, passive_object::PassiveObjectDocument,
};
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc};

/// 对所有 ACT 严格检查指令支持度，另外统计 OBJ 可实例化数量。
fn main() -> Result<()> {
    let archive = Archive::open("dnf-client/Script.pvf", &KeyMaterial::default())?;
    let mut errors = BTreeMap::<String, String>::new();
    let mut actions = 0;
    let mut strict_issues = BTreeMap::new();
    let mut objects = 0;
    let mut live = 0;
    let mut without_motion = Vec::new();
    let mut missing_effects = BTreeMap::new();
    // 先编译所有 ACT，索引与归档目录排列无关。
    let mut entries = archive.entries().iter().collect::<Vec<_>>();
    entries.sort_by_key(|entry| !entry.path.ends_with(".act"));
    for entry in entries {
        let path = &entry.path;
        if path.ends_with(".act") {
            let doc = ActionDocument::parse(&archive.read_entry(entry)?)?;
            match Program::compile(&doc) {
                Ok(_) if doc.base_animation().is_some() => actions += 1,
                Ok(_) => {
                    errors.insert(path.clone(), "missing ACT motion".to_owned());
                }
                Err(e) => {
                    errors.insert(path.clone(), e.to_string());
                }
            }
        } else if path.ends_with(".obj") {
            let doc = PassiveObjectDocument::parse_for_playback(&archive.read_entry(entry)?)?;
            // 保留直接引用 ACT 的严格诊断；不能把运行时可以截断的组计为完整解析。
            for name in doc
                .basic_action
                .iter()
                .chain(doc.actions.iter())
                .chain(doc.last_action.iter())
                .filter(|name| !name.is_empty())
            {
                if let Ok(act) = dnf_pvf::passive_object::relative(path, name)
                    && !strict_issues.contains_key(&act)
                    && let Some(reason) = errors.get(&act)
                {
                    strict_issues.insert(act, reason.clone());
                }
            }
            let result = (|| -> Result<()> {
                anyhow::ensure!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
                let def = ObjectDefinition::audit_document(&archive, 0, path.clone(), doc)?;
                if !def.missing_effects.is_empty() {
                    missing_effects.insert(path, def.missing_effects.clone());
                }
                if doc_empty_motion(&def.document) {
                    without_motion.push(path);
                }
                objects += 1;
                let mut world = ObjectWorld::default();
                world
                    .create(Arc::new(def), [0.; 3], true, 0)
                    .context("spawn")?;
                for time in [16, 100, 500, 1000] {
                    world.advance(time, [0; 3], true).context("advance")?;
                }
                Ok(())
            })();
            match result {
                Ok(()) => live += 1,
                Err(e) => {
                    errors.insert(path.clone(), format!("{e:#}"));
                }
            }
        }
    }
    check_independent_instances(&archive)?;
    let mut world = ObjectWorld::default();
    for id in [8889, 8752, 8066] {
        let def = ObjectDefinition::load(&archive, id).with_context(|| format!("object {id}"))?;
        world.create(def.into(), [0.; 3], true, 0)?;
    }
    world.instances[2].hit(0)?;
    world.advance(1000, [0; 3], true)?;
    let survivors = world
        .instances
        .iter()
        .map(|o| json!([o.definition.index, o.position()]))
        .collect::<Vec<_>>();
    let mut clock = ObjectWorld::default();
    clock.create(
        ObjectDefinition::load(&archive, 8043)?.into(),
        [0.; 3],
        true,
        0,
    )?;
    clock.advance(9999, [0; 3], true)?;
    let before = clock.instances.len();
    clock.advance(10000, [0; 3], true)?;
    let mut children = ObjectWorld::default();
    let mut particles = dnf_game::particle_scene::ParticleScene::default();
    for index in [8677, 8173] {
        children.create(
            ObjectDefinition::load(&archive, index)?.into(),
            [0., 0., 100.],
            true,
            0,
        )?;
    }
    let mut spawned = false;
    let mut animated = false;
    for now in (0..=1000).step_by(16) {
        children.advance(now, [0; 3], true)?;
        particles.advance(&archive, &mut children, now)?;
        spawned |= children
            .instances
            .iter()
            .any(|v| v.definition.index == 8679 && v.particle.is_some());
        animated|=particles.particles.iter().any(|p|matches!(&p.visual,dnf_game::particle_scene::Visual::Animation(_,c) if c.frame.is_some()));
        if spawned && animated {
            break;
        }
    }
    println!(
        "{}",
        json!({"missing_effects":missing_effects,"strict_references":strict_issues,"action_states":action_states(&archive)?,"timer":[before,clock.instances.len()],"animated":animated,"spawned":spawned,"no_basic_motion":without_motion,"programs":actions,"definitions":objects,"advanced":live,"errors":errors,"survivors":survivors})
    );
    Ok(())
}

/// 同时取状态号、绘制使用的 ANI、攻击框和命中历史，区分记录状态与重装动作。
fn snapshot(object: &PassiveObject) -> serde_json::Value {
    json!({
        "state":object.received_state, "id":object.id, "position":object.position(),
        "right":object.motion.right, "path":object.animation_path(),
        "frame":object.animation.as_ref().and_then(|a| a.frame),
        "attack":object.attack.is_some(), "boxes":object.attack_boxes(),
        "history":object.history.objects.contains(&9), "attached":object.attached.len(),
    })
}

/// 按真实 ACT 分开触发水滴的落地和命中，随后重复销毁并推进末动作至结束边界。
fn action_states(archive: &Archive) -> Result<serde_json::Value> {
    let mut world = ObjectWorld::default();
    let water = Arc::new(ObjectDefinition::load(archive, 8513)?);
    world.create(water.clone(), [19., 88., 17.], false, 0)?;
    world.create(water.clone(), [0.; 3], true, 0)?;
    let mut samples = Vec::new();
    for now in [0, 100, 200, 300] {
        world.advance(now, [0; 3], true)?;
        samples.push(world.instances.iter().map(snapshot).collect::<Vec<_>>());
        if now == 0 {
            for obj in &mut world.instances {
                obj.history.objects.insert(9);
            }
            world.instances[0].hit(now)?;
        }
    }
    world.instances[0].destroy()?;
    world.instances[0].destroy()?;
    let mut removed = Vec::new();
    for now in [300, 1799, 1800] {
        world.advance(now, [0; 3], false)?;
        removed.push(world.instances.iter().map(snapshot).collect::<Vec<_>>());
    }
    // 从空中推进到 Z 恰为零，验证在已播放的帧上请求缺失槽也不重启时钟。
    let mut falling = ObjectWorld::default();
    falling.create(water, [0., 0., 1.], true, 0)?;
    falling.advance(100, [0; 3], true)?;
    let above = snapshot(&falling.instances[0]);
    falling.instances[0].motion.position[2] = 0.;
    falling.advance(200, [0; 3], true)?;
    let landed = snapshot(&falling.instances[0]);

    // 8260 的第 4 帧请求实际存在的 CUSTOM 0。随后分别检查越界、重复安装和返回。
    let mut valid = ObjectWorld::default();
    valid.create(
        ObjectDefinition::load(archive, 8260)?.into(),
        [0.; 3],
        true,
        0,
    )?;
    let mut switches = Vec::new();
    for now in [319, 320, 400] {
        valid.advance(now, [0; 3], true)?;
        switches.push(snapshot(&valid.instances[0]));
    }
    let obj = &mut valid.instances[0];
    for state in [3, 2, 0, 0] {
        obj.history.objects.insert(9);
        obj.receive_action_state(state, 400)?;
        switches.push(snapshot(obj));
    }

    // 仅在内存副本插入空槽，验证下标保留，后面的有效槽不会左移。
    let (path, mut doc) = PassiveObjectDocument::load(archive, 8260)?;
    doc.actions.insert(0, String::new());
    let def = ObjectDefinition::from_document(archive, 8260, path, doc)?;
    let mut sparse = ObjectWorld::default();
    sparse.create(def.into(), [0.; 3], true, 0)?;
    let obj = &mut sparse.instances[0];
    obj.history.objects.insert(9);
    obj.receive_action_state(2, 0)?;
    let empty = snapshot(obj);
    obj.receive_action_state(3, 0)?;
    let occupied = snapshot(obj);

    // 8241 的额外动作下标 2 对应 Barricade02_down，末帧请求 STAND END。
    let mut wall = ObjectWorld::default();
    wall.create(
        ObjectDefinition::load(archive, 8241)?.into(),
        [0.; 3],
        true,
        0,
    )?;
    wall.instances[0].receive_action_state(4, 0)?;
    let mut deferred = Vec::new();
    for now in [0, 500, 599, 600] {
        wall.advance(now, [0; 3], true)?;
        deferred.push(snapshot(&wall.instances[0]));
    }
    // 仅在声明副本中把同一 ACT 用作基础动作。AUTOEND 缺省值随构造参数变化。
    let (path, mut doc) = PassiveObjectDocument::load(archive, 8241)?;
    doc.basic_action = Some(doc.actions[2].clone());
    let def = ObjectDefinition::from_document(archive, 8241, path, doc)?;
    let mut basic = ObjectWorld::default();
    basic.create(def.into(), [0.; 3], true, 0)?;
    basic.advance(500, [0; 3], true)?;
    basic.advance(600, [0; 3], true)?;
    Ok(
        json!({ "water":samples, "removed":removed, "falling":[above,landed],
            "switches":switches, "sparse":[empty,occupied], "deferred":deferred,
            "basic_end":snapshot(&basic.instances[0]) }),
    )
}

/// 缺少主体的专用对象单独计数，不能把空时钟推进当成专用机制通过。
fn doc_empty_motion(doc: &PassiveObjectDocument) -> bool {
    doc.basic_action.as_deref().is_none_or(str::is_empty)
        && doc.basic_motion.as_deref().is_none_or(str::is_empty)
}

/// 同一资源的两个实例必须分别持有 ANI、ATK、命中历史和贯穿结果。
fn check_independent_instances(archive: &Archive) -> Result<()> {
    let mut world = ObjectWorld::default();
    let definition = Arc::new(ObjectDefinition::load(archive, 20021)?);
    for _ in 0..2 {
        world.create(definition.clone(), [0.; 3], true, 0)?;
    }
    let [first, second] = world.instances.as_mut_slice() else {
        anyhow::bail!("missing object pair")
    };
    first.history.objects.insert(9);
    second.history.objects.insert(10);
    first.select_motion(archive, 1, 0)?;
    dnf_game::global::attack::SetCurrentAttackInfoFromCustomIndex(first, archive, 0)?;
    anyhow::ensure!(
        first.animation_path() != second.animation_path()
            && first.history.objects.is_empty()
            && second.history.objects.contains(&10),
        "shared instance state"
    );
    first.piercing_power = Some(25);
    first.resolve_piercing(5, || 1999)?;
    anyhow::ensure!(!first.dead, "strict piercing comparison");
    first.resolve_piercing(5, || 2000)?;
    anyhow::ensure!(first.dead && !second.dead, "piercing boundary");
    world.advance(16, [0; 3], true)?;
    anyhow::ensure!(world.instances.len() == 1, "destroyed object retained");
    Ok(())
}
