//! 使用洛兰的 MAP 与正式装备调度，验证飞行和爆炸对象在战斗里的绘制及命中。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::character::{
    action_entry::ActionEntryEnvironment,
    equipment_effects::{EquipmentEvent, EventContext},
    motion_player::AttackSelection,
};
pub(super) use super::benchmark_room::{setup_monsters, swordman_details, LORIEN, ASTRAY_THIEF};

/// 使用真实登记的入口、普通怪物和确定性房间种子，避免以抽取次数作为通过条件。
pub(super) fn setup(assets: &mut Assets, draw: u32) -> Result<(DungeonScene, ActiveCharacter)> {
    setup_monsters(assets, draw, 1, LORIEN)
}

/// 同一帧保留地图和角色，移除这一件物体再绘制，检查该物体自身确实产生可见像素。
fn visible(
    scene: &DungeonScene,
    active: &mut ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    index: usize,
) -> Result<usize> {
    let mut canvas = Canvas::mobile()?;
    scene
        .scene(assets, font, active)?
        .render(assets, font, &mut canvas)?;
    let removed = active.player.objects.instances.remove(index);
    let mut particles = vec![];
    if removed.definition.index == 48031 {
        // ShootingStarExp.ani 只有攻击框。只去掉爆炸自身的三组粒子，保留飞行尾焰。
        use dnf_game::particle_scene::Visual;
        for (i, particle) in std::mem::take(&mut active.player.particles.particles)
            .into_iter()
            .enumerate()
        {
            let path = match &particle.visual {
                Visual::Animation(path, _) | Visual::Image(path, _) => path.to_ascii_lowercase(),
                _ => String::new(),
            };
            if [
                "bigexp",
                "fireexplosionparticle",
                "expsmoke",
                "shootingstarexpetc",
            ]
            .iter()
            .any(|name| path.contains(name))
            {
                particles.push((i, particle));
            } else {
                active.player.particles.particles.push(particle);
            }
        }
    }
    let mut other = Canvas::mobile()?;
    scene
        .scene(assets, font, active)?
        .render(assets, font, &mut other)?;
    let count = canvas
        .pixels
        .iter()
        .zip(&other.pixels)
        .filter(|(a, b)| a != b)
        .count();
    if count > 0
        && let Some(path) = std::env::var_os("DNF_HIT_OUTPUT")
    {
        canvas.save(
            &std::path::Path::new(&path).join(format!("meteor-{}.png", removed.definition.index)),
        )?;
    }
    for (i, p) in particles {
        active.player.particles.particles.insert(i, p);
    }
    active.player.objects.instances.insert(index, removed);
    Ok(count)
}

/// 注入攻击成功事件，保留条件抽取、预警、控制端碰撞、战斗结算及动画消费者。
#[test]
fn elemental_hit_meteor() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let m = &scene.combat.battle.monsters[0];
    let [x, y, _] = m.position();
    scene.world.follow_world([x, y]);
    let initial = m.hp;
    let resources = &mut active.player.runtime.resources;
    let handle = resources.load_attack(&assets.pvf, AttackSelection::Normal(0))?;
    resources.install_attack_info(handle)?;
    let attack = &resources.motions.attack;
    assert!(attack.elemental_properties.contains(&0));
    let ctx = EventContext {
        target: Some(m.identity()),
        ..EventContext::from_attack(attack)
    };
    scene.event(
        &mut active,
        &assets.pvf,
        EquipmentEvent::AttackSuccess,
        ctx,
        0,
    )?;
    let mut seen = std::collections::BTreeMap::new();
    let mut reports = vec![];
    let mut identities = std::collections::BTreeMap::new();
    let mut started = std::collections::BTreeMap::new();
    for now in (0..=4200).step_by(16) {
        let player = &mut active.player;
        player.update(now, &Default::default(), Some(scene.world.collision_map()))?;
        player.advance_particles(&assets.pvf)?;
        let battle = &mut scene.combat.battle;
        battle.update(player, scene.world.collision_map(), now, &[])?;
        let monster = &mut battle.monsters[0];
        for p in monster.take_damage_reports() {
            eprintln!("report {now} {p:?}");
            reports.push(p);
        }
        for i in 0..active.player.objects.instances.len() {
            let o = &active.player.objects.instances[i];
            let id = o.definition.index;
            identities.insert(o.local_identity(), id);
            let elapsed = now - *started.entry(id).or_insert(now);
            if !seen.contains_key(&id)
                && elapsed
                    >= match id {
                        48012 => 160,
                        48030 => 720,
                        _ => 176,
                    }
            {
                let n = visible(&scene, &mut active, &mut assets, &mut font, i)?;
                if n > 0 {
                    seen.insert(id, n);
                }
            }
        }
    }
    eprintln!(
        "visible {seen:?} hp {initial} -> {}",
        scene.combat.battle.monsters[0].hp
    );
    for id in [48012, 48030, 48031] {
        assert!(seen.contains_key(&id), "missing {id}");
    }
    assert!(scene.combat.battle.monsters[0].hp < initial);
    for id in [48030, 48031] {
        let hits = reports
            .iter()
            .filter(|p| {
                identities.get(&p.attacker) == Some(&id)
                    && p.applied > 0
                    && p.target == scene.combat.battle.monsters[0].identity()
            })
            .count();
        assert_eq!(hits, 1, "damage from {id}, identities {identities:?}");
    }
    assert!(active.player.objects.instances.is_empty());
    Ok(())
}

/// 以真实普攻第一段的攻击框对齐受击位置，供怪物和 APC 共用。
pub(super) fn place_attack(assets: &Assets, active: &mut ActiveCharacter, [x, y]: [i32; 2]) -> Result<()> {
    use dnf_game::character::{action_entry::ActionMotion, movement::MovementDirection};
    let r = &mut active.player.runtime;
    let resources = &mut r.resources;
    resources.facing = MovementDirection::Right;
    let handle = resources.load_attack(&assets.pvf, AttackSelection::Normal(0))?;
    resources.install_attack_info(handle)?;
    let motions = &mut resources.motions;
    let key = motions
        .body_motion(ActionMotion::NormalAttack, 0)
        .context("normal motion")?;
    motions.setCurrentAnimation(Some(key))?;
    let frames = motions.getCurrentAnimation().unwrap().1.clip.frames.len();
    let mut placed = false;
    for i in 0..frames {
        motions.seek_frame(i.try_into()?, 0)?;
        motions.advance(0)?;
        if let Some([dx, dy, _, w, d, _]) = motions.current_attack_boxes().first().copied() {
            r.physics.axes[0].position = (x - dx - w / 2) as f32;
            r.physics.axes[1].position = (y - dy - d / 2) as f32;
            placed = true;
            break;
        }
    }
    assert!(placed);
    r.attack_enabled = true;
    Ok(())
}

/// 实际普攻动作的武器框与怪物相交，由控制端接收分派事件四和零，不直接写入装备事件。
#[test]
fn elemental_hit_contact() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, mut active) = setup(&mut assets, 1)?;
    let m = &scene.combat.battle.monsters[0];
    let [x, y, _] = m.position();
    scene.world.follow_world([x, y]);
    let id = m.identity();
    let before = m.hp;
    place_attack(&assets, &mut active, [x, y])?;
    let battle = &mut scene.combat.battle;
    battle.update(&mut active.player, scene.world.collision_map(), 0, &[])?;
    let events = std::mem::take(&mut battle.equipment_hits);
    assert_eq!(
        events
            .iter()
            .map(|(event, _)| event.code())
            .collect::<Vec<_>>(),
        [4, 0]
    );
    assert!(battle.monsters[0].hp < before);
    assert!(battle.effects.iter().any(|hit| hit.element_mask == 0x20));
    let mut plain = crate::hit_layers::HitLayers::default();
    plain.advance(
        battle.effects.iter().cloned().map(|mut hit| {
            hit.element_mask = 0;
            hit
        }),
        &mut assets,
        0,
    )?;
    scene
        .combat
        .impacts
        .advance(battle.effects.drain(..), &mut assets, 0)?;
    let mut font = Font::new(assets.font()?)?;
    let mut frame = Canvas::mobile()?;
    let mut other = Canvas::mobile()?;
    scene
        .scene(&mut assets, &mut font, &mut active)?
        .render(&mut assets, &mut font, &mut frame)?;
    std::mem::swap(&mut scene.combat.impacts, &mut plain);
    scene
        .scene(&mut assets, &mut font, &mut active)?
        .render(&mut assets, &mut font, &mut other)?;
    std::mem::swap(&mut scene.combat.impacts, &mut plain);
    let pixels = frame
        .pixels
        .iter()
        .zip(other.pixels.iter())
        .filter(|(a, b)| a != b)
        .count();
    eprintln!(
        "contact: fire pixels {pixels}, hp {before} -> {}",
        scene.combat.battle.monsters[0].hp
    );
    assert!(pixels > 0);
    if let Some(path) = std::env::var_os("DNF_HIT_OUTPUT") {
        frame.save(&std::path::Path::new(&path).join("contact.png"))?;
    }
    for (event, ctx) in events {
        assert_eq!(ctx.target, Some(id));
        assert_eq!(ctx.elements, [0]);
        scene.event(&mut active, &assets.pvf, event, ctx, 0)?;
    }
    assert!(
        active
            .player
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 48012)
    );
    // 保留普攻造成的实际击退和受击状态，继续同一局，分离刀身和后续物件的扣血。
    let _ = scene.combat.battle.monsters[0].take_damage_reports();
    let after = scene.combat.battle.monsters[0].hp;
    let mut sources = std::collections::BTreeMap::new();
    let mut damage = vec![];
    for now in (16..=4200).step_by(16) {
        let player = &mut active.player;
        player.update(now, &Default::default(), Some(scene.world.collision_map()))?;
        player.advance_particles(&assets.pvf)?;
        for object in &player.objects.instances {
            sources.insert(object.local_identity(), object.definition.index);
        }
        let battle = &mut scene.combat.battle;
        battle.update(player, scene.world.collision_map(), now, &[])?;
        for p in battle.monsters[0].take_damage_reports() {
            if p.target == id
                && let Some(&index) = sources.get(&p.attacker)
            {
                damage.push((index, p.applied));
            }
        }
    }
    let hp = scene.combat.battle.monsters[0].hp;
    eprintln!("after weapon {after}, object damage {damage:?}, hp {hp}");
    assert!(
        hp < after
            && damage
                .iter()
                .any(|&(index, amount)| index == 48031 && amount > 0)
    );
    Ok(())
}

/// 从剑刃范围外按普通攻击，一次只验证一个投射物自己的伤害和回收。
#[test]
fn equipment_sunslasher_hit() -> Result<()> {
    for right in [true, false] {
        check_sunslasher_hit(right)?;
    }
    Ok(())
}

/// 两个朝向各用独立战斗实例，角色与目标纵向错开，防止仅靠直线运动通过测试。
fn check_sunslasher_hit(right: bool) -> Result<()> {
    use dnf_game::character::{movement::MovementDirection, state::CharacterState};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut scene, mut active) =
        super::benchmark_room::setup_weapon(&mut assets, 0, 1, LORIEN, 28284)?;
    let m = &scene.combat.battle.monsters[0];
    let [x, y, _] = m.position();
    let before = m.hp;
    let target = m.identity();
    scene.world.follow_world([x, y]);
    let r = &mut active.player.runtime;
    r.physics.axes[0].position = (x + if right { -180 } else { 180 }) as f32;
    r.physics.axes[1].position = (y - 12) as f32;
    r.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    scene.update_auras(&mut active, &assets.pvf, 0)?;
    scene.equipment_skills(&mut active, &assets.pvf, 0)?;
    assert!(active.player.runtime.queue.addSetStatePacket(
        CharacterState::NormalAttack,
        vec![0],
        1,
        true,
        false
    ));
    active.player.apply_before_collisions(None)?;
    scene.equipment_state_changed(&mut active, &assets.pvf, 0)?;
    let o = &active.player.objects.instances[0];
    let id = o.local_identity();
    let start = o.position();
    assert_eq!(o.definition.index, 8085);
    assert_eq!(o.candidate().team, Some(0));
    assert_eq!(o.motion.right, right);
    assert_eq!(start[2], 50);
    let attack = o.attack.as_ref().unwrap();
    assert!(attack.weapon_damage_apply && attack.elemental_properties.contains(&0));
    assert_eq!((attack.attack_type, attack.damage_bonus), (1, -30));
    let mut reports = vec![];
    for now in (16..=1104).step_by(16) {
        scene.update_auras(&mut active, &assets.pvf, now)?;
        let player = &mut active.player;
        player.update(now, &Default::default(), Some(scene.world.collision_map()))?;
        player.advance_particles(&assets.pvf)?;
        if now == 16 {
            // 初速 400 的追踪原点先截断，速度 200 的 PTL 位移再单独截断。
            let direction = if right { 1 } else { -1 };
            let anchor = (start[0] * 1000 + direction * 400 * now) / 1000;
            let position = player.objects.instances[0].position();
            assert_eq!(position[0], anchor + direction * (200 * now / 1000));
        }
        if now == 96 {
            let [px, py, _] = player.objects.instances[0].position();
            assert!(py > start[1]);
            assert!(if right { px > start[0] } else { px < start[0] });
        }
        let battle = &mut scene.combat.battle;
        battle.update(player, scene.world.collision_map(), now, &[])?;
        reports.extend(battle.monsters[0].take_damage_reports());
        if now == 96 {
            assert!(visible(&scene, &mut active, &mut assets, &mut font, 0)? > 0);
        }
    }
    assert_eq!(reports.len(), 1, "{reports:?}");
    let report = &reports[0];
    assert_eq!((report.attacker, report.target), (id, target));
    assert!(report.applied > 0);
    assert_eq!(before - scene.combat.battle.monsters[0].hp, report.applied);
    assert!(active.player.objects.instances.is_empty());
    Ok(())
}
