//! 逐帧记录真实 ACT 的跳帧和输出，并让贯穿边界通过公共命中接收入口。
use anyhow::Result;
use dnf_game::{
    action::Command,
    combat::{character_hit::receive_attack_hit, damage::DamageRules},
    jobs::player::PlayerCharacter,
    particle::{ParticleMotion, Spawn},
    particle_scene::ParticleScene,
    passive_object::{ObjectDefinition, ObjectWorld},
};
use dnf_protocol::peer::HitPacket;
use dnf_pvf::{
    Archive, KeyMaterial, particle::ParticleDocument, passive_object::PassiveObjectDocument,
};
use serde_json::{Value, json};

/// 直接读取未登记在列表中的脚本，只记录生成请求，不补造缺失的子对象。
fn sequence(a: &Archive, path: &str) -> Result<Value> {
    let doc = PassiveObjectDocument::parse(&a.read(path)?)?;
    let def = ObjectDefinition::from_document(a, 0, path.into(), doc)?;
    let mut world = ObjectWorld::default();
    world.create(def.into(), [17., 35., 0.], false, 0)?;
    let mut events = Vec::new();
    for tick in 1..=125 {
        world.advance(tick * 16, [0; 3], true)?;
        for (_, pos, right, event) in world.outputs.drain(..) {
            events.push(match event {
                Command::Sound(s) => json!(s),
                Command::Shake(v) => json!(v),
                Command::Create(c) => json!({"index":c.index, "origin":pos, "right":right}),
                Command::Particle(path, _) => json!(path),
                _ => continue,
            });
        }
        if world.instances.is_empty() {
            break;
        }
    }
    Ok(json!({"events":events, "live":world.instances.len()}))
}

/// 使用同一颗零贯穿力的普通弹验证 STUCK、控制归属和重复通知。
fn stuck(a: &Archive, controlling: bool) -> Result<Value> {
    let mut source = PlayerCharacter::load_job(a, 2, [0.; 3], 0, 0, 1, 0)?;
    let mut target = PlayerCharacter::load_initial(a, [20., 0., 0.], 0, 0)?;
    source.runtime.controlling = controlling;
    target.runtime.network_identity = Some([2, 1]);
    let mut world = ObjectWorld::default();
    world.create(ObjectDefinition::load(a, 22001)?.into(), [0.; 3], true, 0)?;
    let object = &mut world.instances[0];
    object.piercing_power = Some(0);
    let packet = HitPacket {
        attacker: object.local_identity(),
        target: [2, 1],
        contact_x_bits: 10f32.to_bits(),
        contact_remaining: [0, 0, 1, 1, 1],
        stuck: true,
        random_seed: 123,
    };
    let rules = DamageRules::load(a)?;
    let before = json!(target.runtime.hp);
    let result = receive_attack_hit(&packet, &mut source, &mut target, &rules, Some(object))?;
    let again = receive_attack_hit(&packet, &mut source, &mut target, &rules, Some(object))?;
    Ok(
        json!({"received":result.received, "callbacks":result.callbacks.len(),
        "destroyed":object.dead, "again":again.received,
        "no_damage":result.damage.is_none() && before == json!(target.runtime.hp)}),
    )
}

/// 对照首次着地与下一次推进的速度，检查停止和滑行的不同轴。
fn landing(a: &Archive, path: &str) -> Result<Value> {
    let doc = ParticleDocument::parse(&a.read(path)?)?;
    let mut motion = ParticleMotion::new(
        Spawn {
            at: 0,
            object: 0,
            position: [0., 0., 1.],
            variation: Default::default(),
            rotation: [0.; 3],
        },
        true,
    );
    for tick in 1..=100 {
        motion.advance(&doc, tick * 16)?;
        if motion.position[2] == 0. {
            let first = motion.velocity;
            motion.advance(&doc, (tick + 1) * 16)?;
            return Ok(json!([first, motion.velocity]));
        }
    }
    anyhow::bail!("particle did not land")
}

/// 故意提交重复技能编号，确保失败后没有残留的新技能和等级上限。
fn rejected_skills(a: &Archive) -> Result<bool> {
    let mut source = PlayerCharacter::load_job(a, 2, [0.; 3], 0, 0, 1, 0)?;
    let before = source.runtime.skills.skills.len();
    let maxima = source.skill_environment.skill_maximum_levels.clone();
    anyhow::ensure!(!source.runtime.skills.skills.contains_key(&1));
    let err = source.install_skills(a, &[[1, 1], [1, 2]]).unwrap_err();
    Ok(err.to_string().contains("duplicate learned skill")
        && source.runtime.skills.skills.len() == before
        && source.skill_environment.skill_maximum_levels == maxima)
}

/// 使用无限连续发射和有限次数的真实 PTL，检查来源消亡和高画质的显示概率。
fn emitters(a: &Archive) -> Result<Value> {
    let mut world = ObjectWorld::default();
    let id = world.create(
        ObjectDefinition::load(a, 22001)?.into(),
        [0., 0., 100.],
        true,
        0,
    )?;
    let mut scene = ParticleScene::default();
    scene.quality = 2;
    for path in [
        "passiveobject/actionobject/monster/silverspoon/particle/shockwave.ptl",
        "passiveobject/actionobject/monster/jeff/particle/bomedestroy1.ptl",
    ] {
        world.outputs.push((
            id,
            [0, 0, 100],
            true,
            Command::Particle(path.into(), [0; 3]),
        ));
    }
    scene.advance(a, &mut world, 0)?;
    let initial = scene.particles.len();
    let first = world
        .instances
        .iter()
        .filter(|o| o.definition.index == 8213)
        .count();
    world.instances[0].destroy()?;
    world.advance(80, [0; 3], true)?;
    scene.advance(a, &mut world, 80)?;
    let after = scene.particles.len();
    world.advance(6000, [0; 3], true)?;
    scene.advance(a, &mut world, 6000)?;
    let times = world
        .instances
        .iter()
        .filter(|o| o.definition.index == 8213)
        .map(|o| (o.motion.spawn.at, o.dead))
        .collect::<Vec<_>>();
    Ok(json!([initial, after, first, times]))
}

/// 从同一份 PVF 运行全部边界样本。
fn main() -> Result<()> {
    let a = Archive::open("dnf-client/Script.pvf", &KeyMaterial::default())?;
    println!(
        "{}",
        json!({
            "box":sequence(&a,"passiveobject/actionobject/event/seria_box.obj")?,
            "dend":sequence(&a,"passiveobject/actionobject/monster/gbl_breeding/litteldend_see.obj")?,
            "stop":landing(&a,"monster/drake/particle/chain1.ptl")?,
            "slide":landing(&a,"monster/magma/particle/ghoulthrowerskull.ptl")?,
            "rejected_skills":rejected_skills(&a)?,
        "emitters":emitters(&a)?,
            "local":stuck(&a,true)?, "remote":stuck(&a,false)?
        })
    );
    Ok(())
}
