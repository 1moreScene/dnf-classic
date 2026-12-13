//! 用同一运行时遍历真实声明并实际创建、推进独立对象。
use anyhow::{Context, Result};
use dnf_game::{
    action::Program,
    passive_object::{ObjectDefinition, ObjectWorld},
};
use dnf_pvf::{
    Archive, KeyMaterial, action::ActionDocument, passive_object::PassiveObjectDocument,
};
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc};

/// 对所有 ACT 严格检查指令支持度，另外统计 OBJ 可实例化数量。
fn main() -> Result<()> {
    let archive = Archive::open("dnf-client/Script.pvf", &KeyMaterial::default())?;
    let mut errors = BTreeMap::new();
    let mut actions = 0;
    let mut objects = 0;
    let mut live = 0;
    let mut without_motion = Vec::new();
    for entry in archive.entries() {
        let path = &entry.path;
        if path.ends_with(".act") {
            let doc = ActionDocument::parse(&archive.read_entry(entry)?)?;
            match Program::compile(&doc) {
                Ok(_) if doc.base_animation().is_some() => actions += 1,
                Ok(_) => {
                    errors.insert(path, "missing ACT motion".to_owned());
                }
                Err(e) => {
                    errors.insert(path, e.to_string());
                }
            }
        } else if path.ends_with(".obj") {
            let doc = PassiveObjectDocument::parse(&archive.read_entry(entry)?)?;
            let result = (|| -> Result<()> {
                anyhow::ensure!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
                let def = ObjectDefinition::from_document(&archive, 0, path.clone(), doc)?;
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
                    errors.insert(path, format!("{e:#}"));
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
        json!({"timer":[before,clock.instances.len()],"animated":animated,"spawned":spawned,"no_basic_motion":without_motion,"programs":actions,"definitions":objects,"advanced":live,"errors":errors,"survivors":survivors})
    );
    Ok(())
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
    first.select_attack(archive, Some(0))?;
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
