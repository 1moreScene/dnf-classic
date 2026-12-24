//! 原布兰兹两种登记共用同一目标附加，真实抗性getter与独立PTL不依赖客户端属性投影。
use super::*;
use crate::action::Key;

/// 复用真实三类受体夹具，移除生成器，换成Noire原工厂的1050和61425。
fn fixture(two: bool) -> Result<(Archive, Room, Battle, PlayerCharacter)> {
    let (pvf, room, mut battle, player) = super::generator_aura::aura_fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    battle.monsters.remove(0);
    for (i, index) in [1050, 61425]
        .into_iter()
        .take(if two { 2 } else { 1 })
        .enumerate()
    {
        let info = MapMonster {
            monster_index: index,
            monster_unique_id: 11000 + i as u16,
            ..battle.monsters[0].info.clone()
        };
        let data = Arc::new(Template::load(
            &pvf,
            &Doc::paths(&pvf)?,
            &info,
            &maps.monster_tables,
            &maps.monster_resources,
            Origin::Map(room.monster_difficulty, 0),
        )?);
        let mut m = Monster::spawn(data, info, [500, 300, 0], true, 0)?;
        m.next_attack = i32::MAX;
        m.set_master(Some(11), 0);
        battle.monsters.push(m);
    }
    Ok((pvf, room, battle, player))
}

/// 500ms公共扫描、半间隔严格门和一次-50火抗，在玩家/APC/MOB真实getter中即时生效，两个主人只挂一份。
#[test]
fn noirpera_fire_resistance_aura_actual_targets() -> Result<()> {
    let (pvf, room, mut battle, mut p) = fixture(true)?;
    let base = [
        p.runtime.attributes.integer("[fire resistance]")?,
        battle.apcs[0]
            .player
            .runtime
            .attributes
            .integer("[fire resistance]")?,
        battle.monsters[0].defense_values().elemental_resistance[0],
    ];
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 1)?;
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 300)?;
    assert!(p.particles.particles.is_empty(), "first PTL is created+300");
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 301)?;
    assert!(!p.particles.particles.is_empty());
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 1501)?;
    assert_eq!(p.runtime.attributes.integer("[fire resistance]")?, base[0]);
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 1502)?;
    assert_eq!(
        p.runtime.attributes.integer("[fire resistance]")?,
        base[0] - 50
    );
    assert_eq!(
        battle.apcs[0]
            .player
            .runtime
            .attributes
            .integer("[fire resistance]")?,
        base[1] - 50
    );
    assert_eq!(
        battle.monsters[0].defense_values().elemental_resistance[0],
        base[2] - 50
    );
    assert_eq!(p.runtime.appendages.element_tolerances().count(), 1);
    assert_eq!(
        battle.apcs[0]
            .player
            .runtime
            .appendages
            .element_tolerances()
            .count(),
        1
    );
    assert_eq!(
        battle.monsters[0]
            .act_attributes
            .as_ref()
            .unwrap()
            .element_tolerances()
            .count(),
        1
    );
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 4503)?;
    assert_eq!(
        p.runtime.attributes.integer("[fire resistance]")?,
        base[0] - 50,
        "later callbacks stacked resistance"
    );
    // 正式装备/光环投影重建后仍保留独立类别，不能把同一-50重复投影。
    let mut projection = crate::character::equipment_effects::StatusProjection::default();
    projection.sync(
        &mut p.runtime.attributes,
        vec![dnf_pvf::equipment::ChangeStatus {
            kind: 20,
            percent: false,
            value: 10.,
        }],
    )?;
    assert_eq!(
        p.runtime.attributes.integer("[fire resistance]")?,
        base[0] - 40
    );
    p.runtime.refresh_base_attributes()?;
    assert_eq!(
        p.runtime.attributes.integer("[fire resistance]")?,
        base[0] - 40
    );
    p.particles.advance(&pvf, &mut p.objects, 4503)?;
    Ok(())
}

/// 原退出直接删除首个本类，第二个仍在范围的主人不自动重挂；真正重入才重开1500ms。
#[test]
fn noirpera_fire_resistance_aura_cross_source_cleanup() -> Result<()> {
    let (_, room, mut battle, mut p) = fixture(true)?;
    let base = p.runtime.attributes.integer("[fire resistance]")?;
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 1)?;
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 1502)?;
    assert_eq!(
        p.runtime.attributes.integer("[fire resistance]")?,
        base - 50
    );
    battle.monsters[1].acknowledged = true;
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 1503)?;
    assert_eq!(p.runtime.attributes.integer("[fire resistance]")?, base);
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 2003)?;
    assert_eq!(p.runtime.attributes.integer("[fire resistance]")?, base);
    battle.monsters[2].position = [1000., 300., 0.];
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 2503)?;
    battle.monsters[2].position = [500., 300., 0.];
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 3003)?;
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 4503)?;
    assert_eq!(p.runtime.attributes.integer("[fire resistance]")?, base);
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 4504)?;
    assert_eq!(
        p.runtime.attributes.integer("[fire resistance]")?,
        base - 50
    );
    let id = battle.monsters[2].identity();
    battle.monsters.retain(|m| m.identity() != id);
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 4505)?;
    assert_eq!(p.runtime.attributes.integer("[fire resistance]")?, base);
    Ok(())
}

/// 反向攻击读同一原防御消费者，-50火抗提升火属性实伤；非控制席保留PTL而不安装抗性子附加或发送0E。
#[test]
fn noirpera_fire_resistance_aura_control_and_defense() -> Result<()> {
    let (pvf, room, mut battle, mut p) = fixture(false)?;
    let mut other = actor(&pvf, 22, [700, 300, 0])?;
    other.runtime.controlling = false;
    let before = battle.monsters[0].defense_values();
    battle.advance_fire_resistance_auras(&mut p, &[&other], &room.collision, 1)?;
    battle.advance_fire_resistance_auras(&mut p, &[&other], &room.collision, 1502)?;
    battle.apply_native_actor_commands(&mut other, &room.collision)?;
    assert!(
        other
            .runtime
            .appendages
            .element_tolerances()
            .next()
            .is_none()
    );
    assert!(other.runtime.resources.statuses.outgoing.is_empty());
    let after = battle.monsters[0].defense_values();
    assert_eq!(
        after.elemental_resistance[0],
        before.elemental_resistance[0] - 50
    );
    // Monster的公开防御资料正是DamageEvent的输入，不在测试里另拼一份减抗计算器。
    assert_eq!(
        after.elemental_resistance[1..],
        before.elemental_resistance[1..]
    );
    for m in battle.monsters.iter_mut().skip(1) {
        let layer = m
            .native_appendage_layers()
            .next()
            .context("missing original etc4 aura layer")?;
        assert_eq!(layer.0.layer, -2);
        let clock = layer.0.clock.frame_start_ms;
        m.switch(State::Moving, 1502)?;
        assert_eq!(
            m.native_appendage_layers()
                .next()
                .unwrap()
                .0
                .clock
                .frame_start_ms,
            clock
        );
    }
    // 保留公共CNChangeStatus的其它抗性来源，首个元素类别清理只影响CNChangeElementTolerance。
    let key = Key::Character([0x111, 11]);
    p.runtime.appendages.set_native_change(
        key,
        vec![dnf_pvf::equipment::ChangeStatus {
            kind: 21,
            percent: false,
            value: 25.,
        }],
    );
    assert!(p.runtime.appendages.remove_element_tolerance());
    p.runtime.refresh_base_attributes()?;
    assert!(p.runtime.appendages.changes().any(|c| c.kind == 21));
    Ok(())
}

/// 原30502火球的正式13接收、真实怪物扣血和伤害回报，不借用只接受骑士来源的42004入口。
fn fire_damage(applied: bool) -> Result<i32> {
    let (pvf, room, mut battle, mut p) = fixture(false)?;
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 1)?;
    if applied {
        battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 1502)?;
    }
    p.runtime.resources.now_ms = 1503;
    let source = battle.monsters[1].identity();
    let target = battle.monsters[0].identity();
    let before = battle.monsters[0].hp;
    let [x, y, z] = battle.monsters[0].position();
    let source_key = battle.monsters[1].instance_candidate().key;
    let stats = battle.monsters[1].attack_values();
    battle.monsters[1].objects.stationary_with_binding(
        crate::passive_object::ObjectSpawn {
            definition: Arc::new(crate::passive_object::ObjectDefinition::load(&pvf, 30502)?),
            level: 58,
            master: Some(source_key),
        },
        [x - 20, y, z],
        true,
        1503,
        Some((dnf_protocol::peer::passive_network(0), Some(41))),
    )?;
    let o = battle.monsters[1].objects.instances.last_mut().unwrap();
    o.inherit_monster(&stats);
    o.set_monster_creator(source);
    let attack = o.attack.as_ref().unwrap();
    assert!(
        attack
            .elemental_properties
            .contains(&dnf_pvf::attack::elemental_property("[fire element]"))
    );
    let hit = dnf_protocol::peer::HitPacket {
        attacker: o.local_identity(),
        target,
        contact_x_bits: (x as f32).to_bits(),
        contact_remaining: [
            y as i16,
            (z + battle.monsters[0].hit_height() / 2) as i16,
            0,
            0,
            0,
        ],
        stuck: false,
        random_seed: 0,
    };
    assert!(
        battle.monster_hit(&mut p, 11, &hit, 1503)?,
        "original FireBall 13 rejected"
    );
    let damage = before - battle.monsters[0].hp;
    assert!(damage > 0);
    assert!(
        battle.monsters[0]
            .sync
            .reports
            .iter()
            .any(|p| p.applied > 0)
    );
    Ok(damage)
}

/// 同一真实火属性即时攻击，只有原火抗光环是否越过延迟门不同，正式命中消费者必须提高实伤。
#[test]
fn noirpera_fire_resistance_aura_actual_fire_damage() -> Result<()> {
    let base = fire_damage(false)?;
    let reduced = fire_damage(true)?;
    assert!(reduced > base, "{base} {reduced}");
    Ok(())
}

/// 578DC0在安装时受对象暂停位阻挡，不在暂停解除后凭空注册；PTL仍可显示。
#[test]
fn noirpera_fire_resistance_aura_pause_registration() -> Result<()> {
    let (_, room, mut battle, mut p) = fixture(false)?;
    let base = p.runtime.attributes.integer("[fire resistance]")?;
    p.runtime.pause_for_hit(100)?;
    assert_ne!(
        p.runtime.movement.pause_kind,
        crate::character::state::PauseKind::None
    );
    battle.monsters[0].pause_object(2000, 0)?;
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 1)?;
    p.runtime.suspend_hit_pause_for_state()?;
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 1502)?;
    assert_eq!(p.runtime.attributes.integer("[fire resistance]")?, base);
    assert!(
        battle.monsters[0]
            .act_attributes
            .as_ref()
            .is_none_or(|a| a.element_tolerances().next().is_none())
    );
    assert!(!p.particles.particles.is_empty());
    Ok(())
}

/// 换房前结束旧世界本类：APC/角色保留各自其它能力，独立PTL实例随后自然回收。
#[test]
fn noirpera_fire_resistance_aura_room_release() -> Result<()> {
    let (_, room, mut battle, mut p) = fixture(false)?;
    let base = p.runtime.attributes.integer("[fire resistance]")?;
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 1)?;
    battle.advance_fire_resistance_auras(&mut p, &[], &room.collision, 1502)?;
    assert_eq!(
        p.runtime.attributes.integer("[fire resistance]")?,
        base - 50
    );
    let count = p.particles.particles.len();
    battle.release_fire_resistance_auras(std::iter::once(&mut p))?;
    assert_eq!(p.runtime.attributes.integer("[fire resistance]")?, base);
    assert_eq!(
        p.particles.particles.len(),
        count,
        "existing particles must not be deleted on appendage exit"
    );
    assert!(
        battle.apcs[0]
            .player
            .runtime
            .appendages
            .element_tolerances()
            .next()
            .is_none()
    );
    assert!(
        battle.monsters[0]
            .act_attributes
            .as_ref()
            .is_none_or(|a| a.element_tolerances().next().is_none())
    );
    p.leave_room_objects(1503)?;
    assert_eq!(p.runtime.attributes.integer("[fire resistance]")?, base);
    Ok(())
}
