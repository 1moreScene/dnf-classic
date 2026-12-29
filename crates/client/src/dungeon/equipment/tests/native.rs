//! 真实 EQU、装备登记与组队回放。概率在登记入口提供边界值，收包不再抽取。
use super::*;
use dnf_game::character::{
    active_status::ActiveStatus,
    equipment_effects::attack::{Activation as Proc, AttackInstances},
};
use dnf_protocol::player::PlayerData;

/// 保留正常角色数据，装备件数、槽和耐久按原始目录构建。
fn items(assets: &Assets, actor: u16, ids: &[u32]) -> Result<(Character, CharacterDetails)> {
    let (mut role, mut details) = loadout(assets, actor)?;
    let base = details.equipment[0].clone();
    details.equipment.clear();
    role.appearance.clear();
    for &id in ids {
        let slot = assets.equipped_catalog()?.get(id)?.slot;
        details.equipment.push(EquippedItem {
            id,
            slot,
            ..base.clone()
        });
        role.appearance.push(dnf_protocol::Appearance {
            slot,
            item: id,
            attribute: 0,
            look: 0,
            enchant: 0,
        });
    }
    Ok((role, details))
}

/// 逐件验证等级差，重复快照、同级检查、升级和旧编号不得重复挂接。
#[test]
fn levels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let catalog = assets.equipment()?;
    for (id, rates) in [
        (10143, [0, 6, 0, 0]),
        (10915, [0, 19, 0, 0]),
        (12140, [0, 5, 0, 0]),
        (12911, [0, 15, 0, 0]),
        (14127, [0, 4, 0, 0]),
        (14905, [0, 12, 0, 0]),
        (16116, [0, 2, 0, 0]),
        (16901, [0, 6, 0, 0]),
        (18123, [0, 3, 0, 0]),
        (18908, [0, 9, 0, 0]),
        (27566, [3, 0, 0, 0]),
        (33075, [3, 0, 2, 0]),
        (33976, [3, 0, 0, 0]),
        (35073, [2, 3, 2, 3]),
    ] {
        let mut a = AttackInstances::default();
        let worn = items(&assets, 9, &[id])?.1.equipment;
        let level = catalog.get(id)?.minimum_level.unwrap() as i8;
        a.install(&catalog, &worn, 0)?;
        assert!(!a.advance_growth(999, level + 1));
        assert!(a.advance_growth(1000, level + 1), "{id}");
        for delta in 1..=2 {
            a.install(&catalog, &worn, 1000)?;
            if delta == 2 {
                assert!(a.advance_growth(2000, level + 2));
            }
            let expected = [4, 5, 31, 32]
                .into_iter()
                .zip(rates)
                .filter(|(_, r)| *r != 0)
                .map(|(k, r)| (k, r * delta))
                .collect::<Vec<_>>();
            assert_eq!(
                a.status_changes(0)
                    .into_iter()
                    .map(|c| (c.kind, c.value as i32))
                    .collect::<Vec<_>>(),
                expected,
                "{id}"
            );
        }
        assert!(!a.advance_growth(3000, level + 2));
        a.install(&catalog, &[], 3100)?;
        assert!(a.status_changes(0).is_empty());
    }
    Ok(())
}

/// 同一次攻击独立判定两条注册，御灵之爪则只判一次并在成功后选取两个不同属性。
#[test]
fn registrations() -> Result<()> {
    use EquipmentEvent::*;
    use Proc::*;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let catalog = assets.equipment()?;
    let ctx = EventContext::default();
    let mut a = AttackInstances::default();
    for (id, event, chance, expected) in [
        (10065, Hit, 10, Object(48063, 1)),
        (10070, Hit, 10, Element(48066, 50)),
        (14069, Hit, 8, Element(48066, 50)),
        (22069, Hit, 5, Object(48058, 10)),
        (27074, AttackSuccess, 3, Object(48032, 0)),
        (27500, AttackSuccess, 5, Element(42004, 40)),
        (27547, AttackSuccess, 5, Object(40008, 40)),
        (33035, EventUseSkill { job: 3, id: 13 }, 3, Timed),
        (33635, EventUseSkill { job: 3, id: 26 }, 3, Timed),
        (33643, EventUseSkill { job: 3, id: 26 }, 3, Timed),
        (33931, EventUseSkill { job: 3, id: 37 }, 8, Timed),
        (24070, Hit, 5, Object(20011, 3)),
        (27961, Hit, 10, Object(48058, 8)),
        (29057, Hit, 10, Object(48058, 6)),
        (27080, AttackSuccess, 3, Object(40002, 100)),
        (39381, AttackSuccess, 3, Object(40002, 100)),
        (27965, AttackSuccess, 2, Object(40002, 50)),
        (29974, AttackSuccess, 2, Object(40002, 150)),
        (31365, AttackSuccess, 2, Object(40002, 20)),
        (31374, AttackSuccess, 2, Object(40002, 80)),
        (31965, AttackSuccess, 2, Object(40002, 30)),
        (27518, AttackSuccess, 2, Element(42004, 100)),
        (27674, AttackSuccess, 4, Element(42004, 100)),
        (31052, AttackSuccess, 2, Element(42004, 20)),
        (31957, AttackSuccess, 2, Element(42004, 20)),
        (31060, AttackSuccess, 5, Element(42005, 50)),
        (29070, AttackSuccess, 2, Timed),
        (29952, AttackSuccess, 1, Timed),
        (33627, EventUseSkill { job: 3, id: 31 }, 3, Timed),
    ] {
        let worn = items(&assets, 9, &[id])?.1.equipment;
        a.install(&catalog, &worn, 0)?;
        assert!(a.activate(event, &ctx, 100, || chance).is_empty(), "{id}");
        assert_eq!(
            a.activate(event, &ctx, 200, || chance - 1),
            [expected],
            "{id}"
        );
        if expected == Timed {
            let duration = match id {
                29952 => 3000,
                33931 => 45000,
                _ => 30000,
            };
            assert!(a.activate(event, &ctx, 201, || 0).is_empty());
            assert!(!a.advance_status(199 + duration));
            assert!(a.advance_status(200 + duration));
        }
    }
    a.install(&catalog, &items(&assets, 9, &[29668])?.1.equipment, 0)?;
    assert!(a.activate(AttackSuccess, &ctx, 100, || 5).is_empty());
    for n in 0..3 {
        let pair = a.activate(AttackSuccess, &ctx, 200, || n);
        assert_eq!(pair.len(), 2);
        assert_ne!(pair[0], pair[1]);
        assert!(pair.into_iter().all(|p| a.allows(p)));
    }
    a.install(&catalog, &items(&assets, 9, &[39364])?.1.equipment, 0)?;
    assert_eq!(
        a.activate(AttackSuccess, &ctx, 200, || 2),
        [Element(42004, 20)]
    );
    assert_eq!(
        a.activate(AttackSuccess, &ctx, 201, || 1),
        [Element(42004, 20), Element(42003, 30)]
    );
    a.install(&catalog, &items(&assets, 9, &[24064])?.1.equipment, 0)?;
    a.activate(
        AttackSuccess,
        &EventContext {
            attack_type: 1,
            ..Default::default()
        },
        100,
        || 0,
    );
    assert!(!a.advance_status(500));
    a.activate(AttackSuccess, &ctx, 501, || 2);
    assert!(!a.advance_status(999));
    assert!(a.advance_status(1000));
    assert_eq!(a.status_changes(0)[0].value, 15.);
    assert_eq!(a.activate(AttackSuccess, &ctx, 2000, || 0), [Timed]);
    assert!(!a.advance_status(31500));
    assert!(a.advance_status(32000));
    Ok(())
}

/// 真实 SET 的整套与拆除，一件不足时不保留随机入口或限时属性。
#[test]
fn sets() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let catalog = assets.equipment()?;
    for ids in [
        &[10087, 12086, 14084, 18072, 16071][..],
        &[10476, 12476, 14475, 18475, 16474],
        &[10875, 12875, 14874, 18875, 16874],
        &[20117, 24120],
    ] {
        let worn = items(&assets, 9, ids)?.1.equipment;
        let mut a = AttackInstances::default();
        a.install(&catalog, &worn, 0)?;
        let ctx = EventContext::default();
        if ids[0] == 20117 {
            assert!(
                a.activate(EquipmentEvent::AttackSuccess, &ctx, 100, || 0)
                    .is_empty()
            );
            assert_eq!(a.inflict(100, || 19), Some(Proc::Object(20013, 5)));
        } else {
            let expected = if ids[0] == 10087 {
                Proc::Object(20011, 6)
            } else {
                Proc::Timed
            };
            assert_eq!(
                a.activate(EquipmentEvent::Hit, &ctx, 100, || 1),
                [expected],
                "{}",
                ids[0]
            );
        }
        a.install(&catalog, &worn[..worn.len() - 1], 200)?;
        assert!(a.activate(EquipmentEvent::Hit, &ctx, 201, || 0).is_empty());
        assert!(a.inflict(201, || 0).is_none());
        assert!(a.status_changes(0).is_empty());
    }
    Ok(())
}

/// 真实场景 NUDP 投递两次，检查 15 的对象、鬼神范围、元素的 13 和控制端 HP。
#[test]
fn party() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.equipment()?;
    let gear = |a: &Assets, id| items(a, id, &[27518, 24070, 22053]);
    let (mut scene, mut actor) = party_with_loadout(&mut assets, 9, 1, gear)?;
    let (mut peer, mut other) = party_with_loadout(&mut assets, 10, 1, gear)?;
    let pvf = &assets.pvf;
    scene.combat.battle.monsters[0].configure_training(
        dnf_game::dungeon::battle::TrainingTarget {
            accurate: true,
            ..Default::default()
        },
        100,
    );
    let target = scene.combat.battle.monsters[0].identity();
    let ctx = EventContext {
        target: Some(target),
        ..Default::default()
    };
    let r = &mut actor.player.runtime;
    for kind in [
        ActiveStatus::Stun,
        ActiveStatus::Sleep,
        ActiveStatus::Confuse,
        ActiveStatus::Blind,
    ] {
        let mut slot = kind.parameters(&r.resources.statuses.table, 10, r.queue.object_flags);
        slot.duration = 10000;
        r.set_active_status(
            kind,
            10,
            slot.duration,
            &slot.parameters,
            Default::default(),
        )?;
        assert_eq!(
            r.resources.statuses.get(kind).instances[0].duration,
            if kind == ActiveStatus::Blind {
                10000
            } else {
                8500
            }
        );
        r.set_active_status(kind, 0, 0, &[], Default::default())?;
    }
    for event in [EquipmentEvent::Hit, EquipmentEvent::AttackSuccess] {
        let effects = actor.attack_instances.activate(event, &ctx, 100, || 0);
        assert_eq!(effects.len(), 1);
        scene.apply_registration(&mut actor, pvf, event, &ctx, effects[0], 100)?;
        assert_eq!(
            scene.outgoing.len(),
            if matches!(event, EquipmentEvent::Hit) {
                1
            } else {
                2
            }
        );
        for msg in transfer(0, std::mem::take(&mut scene.outgoing))? {
            assert!(peer.receive(9, msg, &mut other, pvf)?);
        }
    }
    for active in [&actor, &peer.others[0].active] {
        let o = active
            .player
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 20011)
            .unwrap();
        assert_eq!(o.level, 3);
        assert!(o.field_scale().is_some());
    }
    assert_eq!(
        peer.combat.battle.monsters[0].take_damage_reports().len(),
        1
    );
    // 复用同一席位换装，检查旧声明撤销、40002 和 48058 的实际创建。
    for (weapon, event, index, level) in [
        (27080, EquipmentEvent::AttackSuccess, 40002, 100),
        (27961, EquipmentEvent::Hit, 48058, 8),
    ] {
        let (role, data) = items(&assets, 9, &[weapon])?;
        actor.install_details(pvf, &role, &data, true)?;
        peer.others[0]
            .active
            .install_details(pvf, &role, &data, true)?;
        let effects = actor.attack_instances.activate(event, &ctx, 200, || 0);
        assert_eq!(effects, [Proc::Object(index, level)]);
        assert!(
            !peer.others[0]
                .active
                .attack_instances
                .allows(Proc::Object(20011, 3))
        );
        scene.apply_registration(&mut actor, pvf, event, &ctx, effects[0], 200)?;
        for msg in transfer(0, std::mem::take(&mut scene.outgoing))? {
            assert!(peer.receive(9, msg, &mut other, pvf)?);
        }
        for active in [&actor, &peer.others[0].active] {
            let object = active
                .player
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == u32::from(index))
                .unwrap();
            assert_eq!(object.level, level);
        }
    }
    Ok(())
}

/// 重复短剑、非武器、卸下与接收端都经过 500 毫秒边界和同一份属性投影。
#[test]
fn king() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.equipment()?;
    let gear = |a: &Assets, id| items(a, id, &[27115]);
    let (mut scene, mut actor) = party_with_loadout(&mut assets, 9, 1, gear)?;
    let (mut peer, mut other) = party_with_loadout(&mut assets, 10, 1, gear)?;
    let pvf = &assets.pvf;
    let mut data = PlayerData::default();
    for (slot, id) in [(3, 27000), (4, 27000), (5, 10143), (6, 27115)] {
        data.inventory.spaces.entry(0).or_default().insert(
            slot,
            Item {
                id,
                slot,
                ..Default::default()
            },
        );
    }
    actor.sync_inventory(&data)?;
    let base = attack_values(&actor)?;
    scene.update_auras(&mut actor, pvf, 499)?;
    assert_eq!(base, attack_values(&actor)?);
    scene.update_auras(&mut actor, pvf, 500)?;
    let count = actor.attack_instances.quick_slot_state().unwrap().3;
    assert_eq!(count, 3);
    assert_eq!(
        actor
            .attack_instances
            .status_changes(400)
            .iter()
            .map(|v| (v.kind, v.value))
            .collect::<Vec<_>>(),
        [(4, 60.), (10, 15.)]
    );
    assert!(attack_values(&actor)?[0] > base[0]);
    for msg in transfer(0, std::mem::take(&mut scene.outgoing))? {
        assert!(peer.receive(9, msg, &mut other, pvf)?);
    }
    assert_eq!(
        attack_values(&actor)?,
        attack_values(&peer.others[0].active)?
    );
    assert_eq!(
        actor
            .player
            .runtime
            .attributes
            .action_speed("[attack speed]")?,
        peer.others[0]
            .active
            .player
            .runtime
            .attributes
            .action_speed("[attack speed]")?
    );
    Ok(())
}

/// 固定时钟和命中正文，经真实战斗入口比较骨戒、裂创与龙牙，命中后不得污染角色基础值。
#[test]
fn target_callbacks() -> Result<()> {
    use dnf_game::dungeon::battle::TrainingTarget;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.equipment()?;
    let mut reports = vec![];
    let seed = (0..2_000_000)
        .find(|&seed| {
            let mut r = dnf_game::random::SeededRandom { seed };
            (0..3).all(|_| r.next_value() % 100 < 2)
        })
        .unwrap();
    for (weapon, ring, counter, target_level) in [
        (27708, true, false, 60),
        (27708, true, true, 60),
        (27708, false, false, 60),
        (27708, false, true, 60),
        (27651, false, false, 60),
        (33335, false, false, 12),
        (33335, false, false, 60),
    ] {
        let gear = |a: &Assets, id| {
            let mut worn = vec![weapon];
            if ring {
                worn.push(24081);
            }
            let (mut role, mut data) = items(a, id, &worn)?;
            if weapon == 33335 {
                role.job = 3;
                let (_, doc) = dnf_pvf::character::Document::for_job(&a.pvf, 3)?;
                data.stats =
                    CharacterStats::new(AttributeRecord::for_level(&doc, 60, 0)?.wire(100))?;
            }
            Ok((role, data))
        };
        let (mut scene, mut actor) = party_with_loadout(&mut assets, 9, 0, gear)?;
        let base = attack_values(&actor)?;
        let battle = &mut scene.combat.battle;
        // 洛兰测试房间默认创建 60 级怪。同级和大等级差分别核对 0E 的实际时长。
        battle.monsters[0].info.monster_level = target_level;
        battle.monsters[0].configure_training(
            TrainingTarget {
                counter,
                accurate: true,
                ..Default::default()
            },
            100,
        );
        let hp = battle.monsters[0].hp;
        let r = &mut actor.player.runtime;
        r.damage.clock = || 0;
        r.damage.random.borrow_mut().seed = seed;
        if weapon == 33335 {
            r.action.current_attack_skill = 4;
        }
        let hit = HitPacket {
            attacker: r.network_identity.unwrap(),
            target: battle.monsters[0].identity(),
            contact_x_bits: 200f32.to_bits(),
            contact_remaining: [180, 0, 10, 10, 10],
            stuck: false,
            random_seed: 128,
        };
        assert!(battle.receive_hit(&mut actor.player, hit.clone())?);
        let m = &mut battle.monsters[0];
        let result = m.take_damage_reports();
        assert_eq!(result.len(), 1);
        assert_eq!(attack_values(&actor)?, base);
        if weapon == 27651 {
            assert_eq!(
                result[0].hp + result[0].applied,
                (hp as f64 * f64::from(0.8_f32)) as i32
            );
        }
        if weapon == 33335 {
            let s = m.statuses.as_ref().context("missing dragon fang status")?;
            let stun = s
                .outgoing
                .iter()
                .find(|p| p.status == 3)
                .context("missing stun packet")?;
            // 58EBEA 直接安装，不受普通攻击异常的等级差修正影响，也不刷新同槽。
            assert_eq!((stun.level, stun.duration), (12, 5000));
            assert!(s.has(ActiveStatus::Stun));
            // 相同 13 重传由命中历史挡住。下一击重置历史，已有眩晕不会重复入槽。
            assert!(!battle.receive_hit(&mut actor.player, hit.clone())?);
            let r = &mut actor.player.runtime;
            r.resources.motions.hit_history.reset_for_attack();
            r.resources.now_ms += 100;
            r.damage.random.borrow_mut().seed = seed;
            assert!(battle.receive_hit(&mut actor.player, hit)?);
            let s = battle.monsters[0].statuses.as_ref().unwrap();
            assert_eq!(s.outgoing.iter().filter(|p| p.status == 3).count(), 1);
        }
        reports.push(result[0].damage);
    }
    // 比较两组的破招倍率，排除公共破招加成以及戒指自带的基础属性。
    assert!(
        reports[1] * reports[2] > reports[0] * reports[3],
        "{reports:?}"
    );
    Ok(())
}

/// 60 秒内的整点恢复与余额合计，并检查穿戴型和限时投影在换装后的清理。
#[test]
fn recovery_and_wear() -> Result<()> {
    use dnf_game::character::regeneration::RegenerationClock;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let catalog = assets.equipment()?;
    let mut a = AttackInstances::default();
    a.install(&catalog, &items(&assets, 9, &[29076])?.1.equipment, 0)?;
    assert_eq!(
        a.status_changes(0)
            .iter()
            .map(|v| (v.kind, v.value))
            .collect::<Vec<_>>(),
        [(0, 20.), (3, 20.)]
    );
    a.install(&catalog, &items(&assets, 9, &[29952])?.1.equipment, 0)?;
    assert_eq!(
        a.activate(EquipmentEvent::AttackSuccess, &Default::default(), 10, || 0),
        [Proc::Timed]
    );
    let mut peer = AttackInstances::default();
    peer.install(&catalog, &items(&assets, 9, &[29952])?.1.equipment, 0)?;
    assert!(peer.receive_status(9, 29952, 2800, 210));
    assert!(!peer.receive_status(9, 29952, 3000, 400));
    assert_eq!(a.status_changes(0), peer.status_changes(0));
    assert!(peer.advance_status(3010));
    assert!(peer.status_changes(0).is_empty());
    let (mut role, mut data) = items(&assets, 9, &[28251])?;
    role.growth = 1;
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, 0)?;
    data.stats = CharacterStats::new(AttributeRecord::for_level(&doc, 60, 1)?.wire(100))?;
    let mut active = ActiveCharacter::from_assets(&mut assets, &role, &data, false, 0)?;
    let player = &mut active.player;
    let r = &mut player.runtime;
    r.controlling = true;
    r.regeneration_clock = RegenerationClock::new(0);
    r.regeneration.reset(0);
    r.hp.value = 1;
    player.usage.mp.value = 1;
    r.resources.now_ms = 60000;
    let hp_rate = r.attributes.integer("[hp regen speed]")?;
    let mp_rate = r.attributes.integer("[mp regen speed]")?;
    r.update_regeneration(&mut player.usage.mp, &mut player.skill_environment)?;
    assert!(
        ((r.hp.value - 1) as f32 + r.regeneration.hp_fraction - (hp_rate as f32 * 0.6 + 20.)).abs()
            < 0.01
    );
    assert!(
        ((player.usage.mp.value - 1) as f32 + r.regeneration.mp_fraction
            - (mp_rate as f32 * 3. + 20.))
            .abs()
            < 0.01
    );
    Ok(())
}

/// 真实 SET、2D、装备时钟和被动对象。验证拆件、远程拒绝重复付费和人型护甲分支。
#[test]
fn specialized_equipment() -> Result<()> {
    use EquipmentEvent::*;
    use dnf_game::character::equipment_sets;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let catalog = assets.equipment()?;
    let mut gear = AttackInstances::default();
    let mut effects = EquipmentEffects::default();
    let mut inventory = BTreeMap::new();
    let ctx = EventContext {
        distance: Some(149),
        magical: Some(false),
        damage_known: true,
        target: Some([0x111, 10]),
        ..Default::default()
    };
    let owner = [0x111, 9];
    let setup =
        |ids: &[u32], gear: &mut AttackInstances, effects: &mut EquipmentEffects| -> Result<()> {
            let worn = items(&assets, 9, ids)?.1.equipment;
            let sets = equipment_sets::collect(&catalog, &worn)?;
            gear.install_selected(&catalog, &worn, &sets, 0)?;
            effects.install(&EffectSource::collect(&catalog, &worn, &sets)?);
            Ok(())
        };
    for (ids, event, proc) in [
        (
            [10100, 12098, 14096, 18083, 16082],
            Hit,
            Proc::Restore("mp", 200),
        ),
        (
            [10457, 12457, 14454, 18455, 16454],
            AttackSuccess,
            Proc::Timed,
        ),
        (
            [11274, 13274, 15273, 19274, 17273],
            Hit,
            Proc::Object(20011, 5),
        ),
        (
            [11274, 13274, 15273, 19274, 17273],
            AttackSuccess,
            Proc::Timed,
        ),
    ] {
        setup(&ids[..4], &mut gear, &mut effects)?;
        assert!(gear.activate(event, &ctx, 10, || 0).is_empty());
        setup(&ids, &mut gear, &mut effects)?;
        assert_eq!(gear.activate(event, &ctx, 20, || 0), [proc], "{ids:?}");
    }
    setup(&[20115], &mut gear, &mut effects)?;
    gear.reserve_guard(|id, n, ms| {
        assert_eq!((id, n, ms), (3036, 1, 60000));
        Ok(true)
    })?;
    gear.reserve_guard(|_, _, _| panic!("duplicate payment"))?;
    assert!(!gear.guarding());
    assert!(gear.settle_status(true, 50));
    assert!(gear.guarding() && !gear.advance_status(60049));
    assert!(gear.advance_status(60050) && !gear.guarding());
    assert!(gear.receive_status(16, 20115, 1000, 60050));
    assert!(!gear.receive_status(16, 20115, 60001, 60051));
    assert!(gear.advance_status(61050));
    gear.reserve_guard(|_, _, _| Ok(true))?;
    assert!(!gear.settle_status(false, 61051));
    gear.reserve_guard(|_, _, _| panic!("repeated rejected payment"))?;
    gear.inventory_changed(&Default::default());
    gear.reserve_guard(|_, _, _| Ok(true))?;
    assert!(gear.settle_status(true, 61060));
    setup(&[10142], &mut gear, &mut effects)?;
    for (mode, damage, n) in [(4, 100, 0), (3, 99, 0), (3, 100, 1)] {
        let test = EventContext {
            mode,
            damage,
            hp_mp: [(500, 1000), (1, 1)],
            ..Default::default()
        };
        let list = effects.trigger(owner, CheckDamage, &test, 100, &mut inventory)?;
        assert_eq!(list.len(), n);
        for a in list {
            assert!(effects.receive(a.packet.clone(), 4)?.is_none());
            assert!(effects.receive(a.packet, 3)?.is_some());
        }
    }
    setup(&[20116, 22110, 24119], &mut gear, &mut effects)?;
    for (event, count) in [(StateChanged, 1), (Death, 9)] {
        let activations = effects.trigger(
            owner,
            event,
            &EventContext {
                state: Some("down"),
                ..Default::default()
            },
            100,
            &mut inventory,
        )?;
        assert_eq!(activations.len(), 1);
        assert_eq!(
            activations[0]
                .effects
                .iter()
                .filter(|e| matches!(e, Effect::SummonMonster(60030, _, 9)))
                .count(),
            count
        );
    }
    for (ids, event) in [
        (&[26030][..], Hit),
        (&[26031], Hit),
        (&[26033], Hit),
        (&[39361], Hit),
        (&[29119], AttackSuccess),
        (&[10092, 12090, 14088, 18075, 16074], Hit),
        (&[10094, 12092, 14090, 18077, 16076], AttackSuccess),
        (&[33630], EventUseSkill { job: 3, id: 17 }),
    ] {
        setup(ids, &mut gear, &mut effects)?;
        let mut seen = false;
        for now in 0..5000 {
            let activations = effects.trigger(owner, event, &ctx, now * 1001, &mut inventory)?;
            for a in activations {
                if ids[0] == 29119
                    && !a
                        .effects
                        .iter()
                        .any(|e| matches!(e, Effect::ElementalWeapon(_)))
                {
                    continue;
                }
                assert_eq!(
                    effects
                        .receive(a.packet.clone(), ctx.mode)?
                        .unwrap()
                        .native_item(),
                    Some(ids[0])
                );
                seen = true;
            }
            if seen {
                break;
            }
        }
        assert!(seen, "{ids:?}");
    }
    let (mut room, mut actor) = party_with_loadout(&mut assets, 9, 1, |a, id| {
        items(a, id, &[20116, 22110, 24119])
    })?;
    room.event(&mut actor, &assets.pvf, Death, Default::default(), 100)?;
    assert_eq!(room.summons.0.len(), 9);
    room.update_auras(&mut actor, &assets.pvf, 101)?;
    for (id, param) in [
        (48063, 1),
        (48032, 0),
        (48058, 10),
        (44002, 100),
        (40008, 40),
        (30054, 2),
        (20011, 5),
    ] {
        let index = actor.player.registered_object(
            &assets.pvf,
            id,
            param,
            [98, 180, 0],
            true,
            100,
            None,
        )?;
        assert!(
            actor
                .player
                .objects
                .instances
                .iter()
                .any(|o| o.id == index && o.definition.index == u32::from(id))
        );
    }
    actor.player.equipment_spell(&assets.pvf, 10094)?;
    Ok(())
}
