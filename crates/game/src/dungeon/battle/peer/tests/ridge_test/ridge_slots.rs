//! 从原始房间、站位、受击和无色消耗进入技能，不用指定攻击槽的入口。
use super::*;
use crate::{
    action::Key,
    character::{action_entry::ActionMotion, state::CharacterState},
};

/// 使用审计表对应放置，5611 的领主身份也随原摆放加载。
fn room(
    map: u16,
    row: u8,
    level: u8,
) -> Result<(&'static Archive, Room, Battle, dnf_protocol::party::Party)> {
    static DATA: std::sync::LazyLock<(Archive, MapCatalog)> = std::sync::LazyLock::new(|| {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &Default::default(),
        )
        .unwrap();
        let maps = MapCatalog::load(&pvf).unwrap();
        (pvf, maps)
    });
    let (pvf, maps) = &*DATA;
    let (mut r, mut b, group) = placement_with_maps(pvf, maps, map, row, level)?;
    if map == 5611 {
        let MapInfo::Create(ref mut data) = r.start.info else {
            unreachable!()
        };
        data.monsters[0].monster_type = 3;
        let mut tiger = data.monsters[0].clone();
        tiger.monster_unique_id += 1;
        tiger.monster_index = 1017;
        tiger.list_index = 0;
        tiger.monster_level = 43;
        tiger.monster_type = 3;
        data.monsters.push(tiger);
        b = Battle::load(pvf, maps, &r, false, 0)?;
    }
    b.install_control(11, Some(group), 0);
    for m in &mut b.monsters {
        m.set_master(Some(11), 0);
    }
    Ok((pvf, r, b, group))
}

/// 861100、866080 的目标为状态四倒地动作，换到实际 ANI 的末帧。
fn prone(p: &mut PlayerCharacter) -> Result<()> {
    let motions = &mut p.runtime.resources.motions;
    motions.setCurrentAnimation(motions.body_motion(ActionMotion::DamageDown, 0))?;
    let last = motions.getCurrentAnimation().unwrap().1.clip.frames.len() as i32 - 1;
    motions.seek_frame(last, 0)?;
    motions.advance(0)?;
    p.runtime.action.state = CharacterState::Damage;
    Ok(())
}

/// 复用原 MOB、原 UID 和出生位置，每次试验的状态、回调和攻击计时独立。
fn reset(m: &mut Monster, origin: [i32; 3]) -> Result<()> {
    *m = Monster::spawn(m.data.clone(), m.info.clone(), origin, true, 0)?;
    m.set_master(Some(11), 0);
    m.control.target = Some(Key::Character([0x111, 11]));
    Ok(())
}

/// 场景中保留实际主目标与额外站立敌人，按自然随机序列驱动公共 AI 和派生类回调。
fn tick(
    b: &mut Battle,
    r: &Room,
    p: &mut PlayerCharacter,
    other: Option<&PlayerCharacter>,
    now: i32,
) -> Result<()> {
    let players = other.into_iter().collect::<Vec<_>>();
    let mut scene: Vec<_> = b
        .monsters
        .iter()
        .filter_map(Monster::object_candidate)
        .collect();
    scene.push(super::super::scasa::character(11, 0, p.runtime.position()));
    if let Some(o) = other {
        scene.push(super::super::scasa::character(22, 1, o.runtime.position()));
    }
    p.objects.install_scene([0x111, 11], false, scene.into());
    p.runtime.resources.now_ms = now;
    b.update(p, &r.collision, now, &players)?;
    Ok(())
}

/// 867A08 在三秒攻击保护期内依然可以追摔。逐一核对各构造器的两个严格距离与抽取。
#[test]
fn ridge_slots_follow_up() -> Result<()> {
    for (id, map, row, level, w, h, rate) in [
        (1012, 5601, 0, 43, 60, 10, 0),
        (50085, 5606, 4, 43, 60, 10, 40),
        (50503, 9000, 0, 45, 60, 10, 40),
        (50088, 5609, 0, 43, 60, 10, 0),
        (50089, 5609, 1, 43, 60, 10, 40),
        (50079, 5610, 1, 43, 66, 11, 30),
        (1014, 5611, 1, 46, 72, 12, 30),
    ] {
        let (pvf, r, mut b, _) = room(map, row, level)?;
        let m = &b.monsters[0];
        assert_eq!(m.info.monster_index, id);
        let origin = m.position();
        let [x, y, _] = origin;
        let mut p = actor(pvf, 11, origin)?;
        prone(&mut p)?;
        for (dx, dy, now, eligible) in [
            (w - 1, h - 1, 1999, false),
            (w, h - 1, 2000, false),
            (w - 1, h, 2000, false),
            (w - 1, h - 1, 2000, true),
            (1 - w, 1 - h, 2000, true),
        ] {
            let mut success = false;
            for seed in 0..64 {
                let m = &mut b.monsters[0];
                reset(m, origin)?;
                p.runtime.physics.axes[0].position = (x + dx) as f32;
                p.runtime.physics.axes[1].position = (y + dy) as f32;
                p.runtime.damage.random.borrow_mut().seed = seed;
                tick(&mut b, &r, &mut p, None, now)?;
                let m = &b.monsters[0];
                let packet = m.state_packet();
                if packet.state == 8 && packet.arguments == [2] {
                    assert!(
                        eligible && rate > 0,
                        "{id} dx={dx} dy={dy} now={now} seed={seed}"
                    );
                    success = true;
                    break;
                }
            }
            assert_eq!(success, eligible && rate > 0, "{id} dx={dx} dy={dy}");
        }
    }
    Ok(())
}

/// 1012、50088 自身追摔率为零。保留倒地主目标，以第二个站立敌人进入 505800 的普通攻击筛选。
#[test]
fn ridge_slots_normal_throw() -> Result<()> {
    for (map, row, id) in [(5601, 0, 1012), (5609, 0, 50088)] {
        let (pvf, r, mut b, _) = room(map, row, 43)?;
        let origin = b.monsters[0].position();
        let [x, y, _] = origin;
        let mut p = actor(pvf, 11, [x + 4, y, 0])?;
        let second = actor(pvf, 22, [x + 4, y, 0])?;
        let mut standing = Vec::new();
        let mut outcomes = [false; 3];
        for event in 0..3 {
            if event == 1 {
                prone(&mut p)?;
            }
            for seed in 0..256 {
                reset(&mut b.monsters[0], origin)?;
                p.runtime.damage.random.borrow_mut().seed = seed;
                tick(&mut b, &r, &mut p, (event == 2).then_some(&second), 3001)?;
                let m = &b.monsters[0];
                let q = m.state_packet();
                if event == 0 {
                    standing.push(q.state);
                }
                if q.state == 8 && q.arguments == [2] {
                    // 同一个随机序列和一个同位的站立敌人。只改当前目标能否追摔，失败应返回 0，不能改选普通拳。
                    assert_eq!(standing[seed as usize], 0, "{id} seed={seed}");
                    assert_eq!(m.control.target, Some(Key::Character([0x111, 11])));
                    outcomes[event] = true;
                    break;
                }
            }
        }
        assert_eq!(outcomes, [false, false, true], "{id}");
    }
    Ok(())
}

/// 真实受创状态经落地、起身和 +5F4 申请攻击。两种女战士需实际产生 30413。
#[test]
fn ridge_slots_get_up() -> Result<()> {
    for (id, map, row, level, slot) in [
        (1013, 5610, 0, 43, 3),
        (55010, 9104, 0, 50, 3),
        (50089, 5609, 1, 43, 5),
    ] {
        let (pvf, r, mut b, _) = room(map, row, level)?;
        let origin = b.monsters[0].position();
        let [x, y, _] = origin;
        let mut p = actor(pvf, 11, [x + 70, y, 0])?;
        p.runtime.attack_enabled = false;
        p.runtime.hit_enabled = false;
        let mut entered = false;
        let mut particles = crate::particle_scene::ParticleScene::default();
        for seed in 0..32 {
            let m = &mut b.monsters[0];
            reset(m, origin)?;
            p.runtime.damage.random.borrow_mut().seed = seed;
            m.enter_reaction(State::Damage, vec![4, 0, 0, 0, 100], 0)?;
            for now in (20..=4500).step_by(20) {
                tick(&mut b, &r, &mut p, None, now)?;
                b.resolve_monster_summons(pvf, &r.collision, &mut p, &mut particles, now)?;
                let m = &b.monsters[0];
                let q = m.state_packet();
                if q.state == 8 && !entered {
                    assert_eq!(q.arguments, [slot], "{id}");
                    entered = true;
                    if slot == 5 {
                        assert_eq!(m.objects.effects.len(), 2);
                        assert!(p.runtime.resources.outputs.iter().any(|o|matches!(o,crate::character::runtime_resources::ActionOutput::SoundResource(tag) if tag=="R_EMRE_MOVINGATK")));
                        break;
                    }
                } else if m.state != State::Damage && !entered {
                    break;
                }
                if entered
                    && m.objects
                        .instances
                        .iter()
                        .any(|o| o.definition.index == 30413)
                {
                    break;
                }
            }
            if entered {
                break;
            }
        }
        assert!(entered, "{id}");
        if slot == 3 {
            assert!(
                b.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 30413),
                "{id}"
            );
        }
    }
    Ok(())
}

/// 角色的真实 20032 粒子经命中包和受体 +274 进入反击，以巴斯图鲁空 int data 作负例。
#[test]
fn ridge_slots_counter() -> Result<()> {
    use crate::passive_object::{ObjectDefinition, moving::load_motion};
    use dnf_protocol::peer::StraightParticle;
    for (id, map, row, level, slot) in [
        (50085, 5606, 4, 43, 3),
        (50503, 9000, 0, 45, 3),
        (50088, 5609, 0, 43, 0),
        (50089, 5609, 1, 43, 3),
        (1014, 5611, 1, 46, 5),
    ] {
        let (pvf, r, mut b, _) = room(map, row, level)?;
        let origin = b.monsters[0].position();
        let [x, y, _] = origin;
        let mut p = actor(pvf, 11, [x - 120, y, 0])?;
        p.runtime.controlling = true;
        p.objects
            .install_scene([0x111, 11], false, Vec::new().into());
        let source = load_motion(pvf, "character/swordman/particle/reflectguardbead.ptl")?;
        let def = std::sync::Arc::new(ObjectDefinition::load(pvf, 20032)?);
        let motion = StraightParticle {
            position: [x as _, y as _, 36],
            right: true,
            straight_x: true,
            speed: source.axes[0].first,
            yaw: 0,
            pitch: 0,
            roll: 0,
            life: 1600,
            alpha: [100; 2],
        };
        let mut acted = false;
        let mut acquired = false;
        for seed in 0..96 {
            let m = &mut b.monsters[0];
            reset(m, origin)?;
            p.objects.instances.clear();
            let o = p
                .objects
                .skill_particle(def.clone(), &source, &motion, -50, 0, None)?;
            o.reflect_guard_bead([150, 1250, 2, -40, 150], 0)?;
            assert!(o.is_projectile());
            let source_id = o.local_identity();
            let source_key = o.candidate().key;
            let bounds = crate::collision::CollisionBox::from_bounds([x, y, 36, 10, 10, 10]);
            p.runtime.damage.random.borrow_mut().seed = seed * 2137;
            let hit = crate::global::network::SendHitObjectPacket(
                &mut p,
                source_id,
                m.identity(),
                bounds,
                seed % 2 == 1,
            );
            assert!(m.receive_attack(&mut p, &hit, true, &b.rules, &mut b.effects, None)?);
            if !hit.stuck && m.control.target == Some(source_key) {
                acquired = true;
            }
            if id == 1014 {
                tick(&mut b, &r, &mut p, None, 1)?;
            }
            let q = b.monsters[0].state_packet();
            if q.state == 8 {
                assert_eq!(q.arguments, [slot], "{id}");
                if id == 1014 {
                    let tiger = b.monsters[1].state_packet();
                    assert_eq!((tiger.state, tiger.arguments), (8, vec![8]));
                }
                acted = true;
            }
            if acted && (acquired || id == 1014) {
                break;
            }
        }
        assert_eq!(acted, slot > 0, "{id}");
        if id != 1014 {
            assert_eq!(acquired, slot > 0, "{id} 未从实际命中的 PTL 取目标")
        };
    }
    Ok(())
}

/// 艾穆利的同一普通攻击槽必须先经过无色消耗才有非零概率。
#[test]
fn ridge_slots_cube() -> Result<()> {
    let (pvf, r, mut b, _) = room(5609, 1, 43)?;
    let origin = b.monsters[0].position();
    let [x, y, _] = origin;
    let mut p = actor(pvf, 11, [x + 38, y, 0])?;
    for used in [false, true] {
        let mut selected = false;
        for seed in 0..128 {
            reset(&mut b.monsters[0], origin)?;
            if used {
                p.cube_events.set(vec![(1, true)]);
            }
            p.runtime.damage.random.borrow_mut().seed = seed * 2137;
            tick(&mut b, &r, &mut p, None, 3001)?;
            let q = b.monsters[0].state_packet();
            if q.state == 8 && q.arguments == [5] {
                selected = true;
                break;
            }
        }
        assert_eq!(selected, used);
    }
    Ok(())
}

/// 50088 的扼喉只有 1% 进入普通候选。相同站位重建，每次只改变共用随机序列。
#[test]
fn charnak_bash_choking() -> Result<()> {
    let (pvf, r, mut b, _) = room(5609, 0, 43)?;
    let origin = b.monsters[0].position();
    let [x, y, _] = origin;
    let mut p = actor(pvf, 11, [x + 4, y, 0])?;
    p.runtime.damage.clock = || 0;
    for seed in 0..4096 {
        reset(&mut b.monsters[0], origin)?;
        p.runtime.damage.random.borrow_mut().seed = seed;
        tick(&mut b, &r, &mut p, None, 3001)?;
        let packet = b.monsters[0].state_packet();
        if packet.state == 8 && packet.arguments == [1] {
            return Ok(());
        }
    }
    anyhow::bail!("5609 巴斯图鲁在近身普通候选中未选中扼喉")
}
