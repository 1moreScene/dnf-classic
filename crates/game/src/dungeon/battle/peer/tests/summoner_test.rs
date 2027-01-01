//! 只使用玩家施法入口、房间控制者和正式的 05/15/16/17 包，独立读原指令样本校验。
use super::*;
use crate::{
    character::{
        StateRequest,
        equipment::{ArmorChange, EquipmentRules},
        equipment_effects::{AuraActor, summon::Summons},
        movement::MovementDirection,
    },
    jobs::mage::MageState,
    skill::learning,
};
use dnf_protocol::{Character, inventory::Item, player::EquippedItem, skill::SkillInfo};
use serde_json::Value;

const OWNER: [u16; 2] = [0x111, 11];

/// 在测试时读取固定版 Python 原指令执行结果，避免将待测代码自身作为期望。
fn evidence() -> Result<Value> {
    Ok(serde_json::from_slice(include_bytes!(
        "../../../../../../../docs/pvf-script/evidence/summoner.json"
    ))?)
}

/// 使用原表真实转职与等级。0 号是金币，3037 是无色小晶块。
pub(super) fn actor(pvf: &Archive, skills: &[[u8; 2]], remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 3, [321., 230., 0.], 2, 0, 60, 2)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.objects.install_scene(OWNER, remote, [].into());
    p.skill_environment.network_identity = Some(OWNER);
    p.runtime.resources.facing = MovementDirection::Right;
    p.install_skills(pvf, skills)?;
    for (slot, id) in [(0, 0), (169, 3037)] {
        p.skill_environment.inventory.observe(&Item {
            slot,
            id,
            additional: 1000,
            ..Default::default()
        });
    }
    Ok(p)
}

/// 输入采样先于技能匹配。测试同一次按键只产生一个请求。
pub(super) fn press(p: &mut PlayerCharacter, id: i32) -> Result<()> {
    let entries = &mut p.runtime.skill_input.entries;
    let i = entries
        .iter()
        .position(|v| *v == Some(id))
        .context("unavailable shortcut")?;
    entries.swap(0, i);
    let mut d = crate::input::BindingInputContext::default();
    d.primary
        .set_key(p.skill_environment.bindings.shortcuts[0], true);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut d, &mut p.runtime, true);
    p.update(10, &held, None)
}

/// 通过公共状态入口安装两阶段向量，不直接创建怪物。
fn cast(p: &mut PlayerCharacter, id: i32) -> Result<()> {
    let s = &p.runtime.skills.skills[&id];
    let args = vec![
        0,
        0,
        id,
        0,
        s.static_data(4, None),
        s.static_data(3, None),
        4,
        4,
    ];
    for arguments in [args, vec![1, 0]] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(())
}

/// 原始 CHR 赠送和教师学习不同。每个专属技能均验证学习门、扣点和前置。
#[test]
fn summoner_teacher_and_growth() -> Result<()> {
    let pvf = crate::test_archive()?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&pvf, 3)?;
    let g = &doc.growtypes[&3];
    let proof = evidence()?;
    for (key, skills) in [
        ("initial", &g.attributes.skills),
        ("awakened", &g.awakenings[&1].awakening_skills),
    ] {
        let actual = skills
            .as_ref()
            .unwrap()
            .iter()
            .flat_map(|s| [s.skill, s.level])
            .collect::<Vec<_>>();
        assert_eq!(proof[key], serde_json::json!(actual));
    }
    let mut actor = Character {
        slot: 0,
        name: String::new(),
        job: 3,
        growth: 2,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    for (key, row) in proof["skills"].as_object().unwrap() {
        let id = key.parse::<u8>()?;
        let table = learning::load(&pvf, 3, id)?;
        actor.growth = 2;
        if matches!(id, 75 | 82) {
            assert_eq!(learning::maximum(&table, id, &actor), Ok(0));
            actor.growth = 0x12;
        }
        let cap = if matches!(id, 75 | 82) {
            &row["awakening"][4]
        } else {
            &row["growth"][2]
        };
        assert_eq!(
            learning::maximum(&table, id, &actor),
            Ok(cap.as_i64().unwrap() as i32)
        );
        let mut book = SkillInfo {
            sp: 1000,
            ..Default::default()
        };
        let needed = learning::required_level(&table, 0).unwrap() as u8;
        actor.level = needed;
        let cost = learning::price(&table, &actor, 0).context("missing price")?;
        for (slot, &[other, lv]) in table.learning.pre_required_skill.iter().enumerate() {
            assert_eq!(
                learning::prepare(&table, id, &actor, &book).unwrap_err(),
                13060,
                "SKL {id}"
            );
            book.skills.push([slot as u8, other as u8, lv as u8]);
        }
        if needed > 0 {
            actor.level = needed - 1;
            assert_eq!(
                learning::prepare(&table, id, &actor, &book).unwrap_err(),
                1250
            );
            actor.level = needed;
        }
        if cost > 0 {
            book.sp = cost - 1;
            assert_eq!(
                learning::prepare(&table, id, &actor, &book).unwrap_err(),
                770
            );
        }
        book.sp = cost;
        let result = learning::prepare(&table, id, &actor, &book)
            .unwrap_or_else(|n| panic!("SKL {id}: {n}"));
        assert_eq!((result.id, result.level, result.sp), (id, 1, 0));
        book.skills.push([result.slot, id, 1]);
        book.validate()?;
        assert_eq!(row["purchase cost"][0], cost, "SP {id}");
        assert_eq!(row["required level"][0], needed, "level {id}");
        let interval = row["required level range"][0].as_u64().unwrap_or_default() as u8;
        for old in 1..=cap.as_u64().unwrap() as u8 {
            let threshold = needed + interval * old;
            let available = threshold <= 60 && i64::from(old) < cap.as_i64().unwrap();
            book.sp = cost;
            if available && interval > 0 {
                actor.level = threshold - 1;
                assert_eq!(
                    learning::prepare(&table, id, &actor, &book).unwrap_err(),
                    1250
                );
            }
            actor.level = threshold.min(60);
            if !available {
                assert_eq!(
                    learning::prepare(&table, id, &actor, &book).unwrap_err(),
                    1250
                );
                break;
            }
            let next = learning::prepare(&table, id, &actor, &book)
                .unwrap_or_else(|n| panic!("SKL {id} level {old}: {n}"));
            assert_eq!((next.slot, next.level, next.sp), (result.slot, old + 1, 0));
            book.skills.last_mut().unwrap()[2] = next.level;
            book.validate()?;
        }
    }
    Ok(())
}

/// 74134F…7417A8 在等级 1 的每一个成功和失败分支；灵魂支配须同时影响时间与寿命。
#[test]
fn summoner_all_casts_and_blocked_costs() -> Result<()> {
    let (pvf, _, _, _) = placement_fixture(7106, 0, 60)?;
    for row in evidence()?["commands"].as_array().unwrap() {
        let id = row["skill"].as_i64().unwrap() as i32;
        let passive = row["passive"].as_u64().unwrap() as u8;
        let mut levels = vec![[id as u8, 1]];
        if passive > 0 {
            levels.push([75, passive]);
        }
        let mut p = actor(&pvf, &levels, false)?;
        let s = &p.runtime.skills.skills[&id];
        let idx = s.static_data(2, None);
        let duration = s.level_data(3, 1, None);
        let limit = row["count"].as_i64().unwrap() as i32;
        let medium = row["medium"].as_i64().unwrap() as i32;
        if medium != 0 {
            p.skill_environment.summoner.spirits.push(([2, 12], medium));
        }
        p.skill_environment.summon_counts.insert(idx, limit);
        let max = p.runtime.attributes.integer("[hp max]")?;
        if id == 82 && row["hp"] != 1000 {
            p.runtime
                .assign_hp(max * 20 / 100 + i32::from(row["hp"] == 201), true);
        }
        let hp = p.runtime.hp.value;
        let mp = p.usage.mp.value;
        assert_eq!(p.shortcut_status(id, 0).reason.is_none(), row["args"].is_array(), "召唤预览 {row}");
        assert!(p.skill_environment.inventory.take_request().is_none());
        assert_eq!((p.runtime.hp.value, p.usage.mp.value), (hp, mp));
        press(&mut p, id).with_context(|| format!("input {row}"))?;
        let q = p
            .runtime
            .pending_request()
            .filter(|q| q.state == CharacterState::Casting);
        assert_eq!(q.is_some(), row["args"].is_array(), "request {row}");
        let items = p.skill_environment.inventory.take_request();
        if let Some(q) = q {
            assert_eq!(row["args"], serde_json::json!(q.arguments), "SKL {id}");
            if id == 82 {
                assert_eq!(p.runtime.hp.value, hp - max * 20 / 100);
            }
            match id {
                44 | 46 | 47 | 82 => {
                    let stack = &items.unwrap()[0];
                    assert_eq!(
                        (stack.id, stack.amount),
                        match id {
                            44 => (0, 110),
                            82 => (3037, 7),
                            _ => (3037, 3),
                        }
                    );
                }
                _ => assert!(items.is_none()),
            }
            p.apply_local_notifications()?;
            p.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments: vec![1, 0],
                priority: 1,
                sent: true,
            })?;
            let circle = p
                .objects
                .skill_circle
                .as_ref()
                .context("missing declaration")?;
            assert_eq!(
                circle.request.duration,
                duration * (100 + 2 * i32::from(passive)) / 100
            );
            assert_eq!(circle.request.index, idx as u32);
        } else {
            assert!(items.is_none());
            assert_eq!((p.runtime.hp.value, p.usage.mp.value), (hp, mp));
        }
    }
    Ok(())
}

/// 为施法者和观察者创建彼此独立的房间，校验所有直接召唤的 15/16/17 时序和怪物属性。
#[test]
fn summoner_circles_replay() -> Result<()> {
    let (pvf, room, mut battle, party) = placement_fixture(7106, 0, 60)?;
    battle.install_control(11, Some(party), 0);
    let (_, _, mut observer, group) = placement_fixture(7106, 0, 60)?;
    observer.install_control(22, Some(group), 0);
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let mut summons = Summons::default();
    let mut remote = Summons::default();
    let levels = [21, 22, 23, 24, 25, 44, 45, 46, 76, 77, 78, 79, 47, 80, 82].map(|id| [id, 1]);
    let mut p = actor(&pvf, &levels, false)?;
    let mut other = actor(&pvf, &levels, true)?;
    for (turn, [skill, _]) in levels.into_iter().enumerate() {
        let now = turn as i32 * 5000;
        let id = i32::from(skill);
        let right = turn % 2 == 0;
        let mut times = Vec::new();
        for player in [&mut p, &mut other] {
            player.runtime.resources.now_ms = now;
            player.runtime.resources.facing = if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            cast(player, id).with_context(|| format!("cast {id}"))?;
        }
        battle.deliver_skill_circles(&pvf, &mut p, &mut summons, 0, 0, now, std::iter::empty())?;
        let start = summons.publish(&mut p.objects, &[OWNER], now)?;
        assert_eq!(start.len(), 1, "start skill {id}");
        let (q, data) = SummonCircleData::decode(&start[0].body)?;
        let effect = q.data[0];
        let mut fake = q.clone();
        fake.data[0] = 5;
        assert!(!other.receive_skill_circle(&pvf, &mut remote, &fake, data, 0, now)?);
        assert!(other.receive_skill_circle(&pvf, &mut remote, &q, data, 0, now)?);
        assert!(!other.receive_skill_circle(&pvf, &mut remote, &q, data, 0, now)?);
        let mut sounds = Vec::new();
        let main = &summons.0.last().unwrap().circle[usize::from(effect == 0)].1;
        let end = main.GetFrameStartTime(i32::MAX);
        let ready = match effect {
            0 => main.GetFrameStartTime(9),
            6 => main.GetFrameStartTime(14),
            _ => end,
        };
        let mut created = None;
        let mut removed = None;
        for dt in (1..=end + 19).step_by(19) {
            let t = now + dt;
            summons.advance(t, &[OWNER])?;
            remote.advance(t, &[OWNER])?;
            p.refresh_skill_delivery(&mut summons)?;
            sounds.extend(summons.0.last_mut().unwrap().take_sounds());
            for msg in summons.publish(&mut p.objects, &[OWNER], t)? {
                times.push(msg.opcode);
                if msg.opcode == SUMMON_MONSTER {
                    created = Some(dt);
                    let a = SummonActorPacket::decode(msg.opcode, &msg.body)?;
                    assert_ne!(a.identity, q.identity);
                    assert_eq!(a.position[2], if matches!(effect, 2 | 4) { 40 } else { 0 });
                    assert_eq!(
                        a.position[0] - q.position[0],
                        if effect == 6 {
                            if right { 100 } else { -100 }
                        } else {
                            0
                        }
                    );
                    other.refresh_skill_delivery(&mut remote)?;
                    assert!(remote.receive_creation(&pvf, OWNER, a, t)?);
                    assert!(!remote.receive_creation(&pvf, OWNER, a, t)?);
                    battle
                        .install_equipment_summons(
                            &pvf,
                            &room.collision,
                            &room,
                            &catalog,
                            &rules,
                            &mut summons,
                            &[],
                            &mut p,
                            t,
                        )
                        .with_context(|| format!("install {id}"))?;
                    observer.install_equipment_summons(
                        &pvf,
                        &room.collision,
                        &room,
                        &catalog,
                        &rules,
                        &mut remote,
                        &[],
                        &mut other,
                        t,
                    )?;
                    let mob = observer
                        .monsters
                        .iter()
                        .find(|m| m.identity() == a.identity)
                        .context("remote monster")?;
                    let local = battle
                        .monsters
                        .iter()
                        .find(|m| m.identity() == a.identity)
                        .context("local monster")?;
                    assert_eq!(
                        (
                            mob.hp,
                            mob.position(),
                            mob.master(),
                            mob.inherited(),
                            mob.source()
                        ),
                        (
                            local.hp,
                            local.position(),
                            local.master(),
                            local.inherited(),
                            local.source()
                        )
                    );
                    assert!(
                        battle.monsters.iter().any(|m| m.identity() == a.identity
                            && m.source() == Some(OWNER)
                            && m.team() == 0),
                        "install {id}"
                    );
                } else {
                    removed = Some(dt);
                    assert!(remote.remove_circle(OWNER, q.identity));
                }
            }
        }
        assert_eq!(times, [SUMMON_MONSTER, DESTROY_OBJECT], "SKL {id}");
        assert!(
            (ready..=ready + 19).contains(&created.unwrap()),
            "delivery {id}: {created:?}, {ready}"
        );
        assert!(
            (end..=end + 19).contains(&removed.unwrap()),
            "removal {id}: {removed:?}, {end}"
        );
        if id == 82 {
            assert_eq!(
                sounds,
                [
                    "CASILLAS_DOOR_FLASH",
                    "CASILLAS_DOOR_OPEN",
                    "BOODONG_CIRCLE_LOOP",
                    "CASILLAS_DOOR_CLOSE"
                ]
            );
        }
    }
    for n in [60006, 60007, 60008, 60009, 60021] {
        assert!(
            battle
                .monsters
                .iter()
                .any(|m| m.info.monster_index == n && m.hp == 0),
            "missing consumed {n}"
        );
        let local = battle
            .monsters
            .iter()
            .find(|m| m.info.monster_index == n)
            .unwrap();
        let remote_m = observer
            .monsters
            .iter_mut()
            .find(|m| m.identity() == local.identity())
            .unwrap();
        assert_eq!(local.state_packet().state, 13);
        assert!(remote_m.receive(&room.collision, ObjectMessage::State(local.state_packet()))?);
        if let Some(hp) = local.hp_change() {
            assert!(remote_m.receive(&room.collision, ObjectMessage::Hp(hp))?);
        }
        assert_eq!(remote_m.state_packet().state, 13);
    }
    // 550997 同一批角色过门，只保留存活且 S6 已置位的 MOB。门和袄索都留在原图。
    let now = 75000;
    let gate = crate::dungeon::PathGate {
        direction: crate::dungeon::Direction::Left,
        position: [321, 230],
        object: 0,
        destination: None,
    };
    let mut next = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, now)?;
    next.enter_from(&battle, now);
    next.transfer_apcs(&mut battle, &mut summons, &room, &gate, &[OWNER], now)?;
    assert!(summons.publish(&mut p.objects, &[OWNER], now)?.is_empty());
    let mut ids: Vec<_> = next
        .monsters
        .iter()
        .filter(|m| m.source() == Some(OWNER))
        .map(|m| m.info.monster_index)
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, [900, 901, 902, 904, 60020, 60022, 60023, 60024, 60030]);
    // 同一批召唤在接收端改用塔的切场规则。旧召唤及其数量登记不能跟入新层。
    let mut tower = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, now)?;
    tower.enter_from(&observer, now);
    let mut room = room;
    room.monster_difficulty.tower = true;
    assert!(observer.monsters.iter().any(|m| m.hp > 0 && m.source() == Some(OWNER)));
    tower.transfer_apcs(&mut observer, &mut remote, &room, &gate, &[OWNER], now)?;
    assert!(!tower.monsters.iter().any(|m| m.source() == Some(OWNER)));
    assert!(remote.0.is_empty());
    let casillas = next
        .monsters
        .iter_mut()
        .find(|m| m.info.monster_index == 60024)
        .unwrap();
    let born = casillas.summon.as_ref().unwrap().born;
    casillas.check_lifetime(born + 39999)?;
    assert!(casillas.hp > 0);
    casillas.check_lifetime(born + 40000)?;
    assert_eq!(casillas.state_packet().state, 13);
    p.runtime.assign_hp(0, true);
    next.retire_summons(&mut p, &[]);
    for m in next.monsters.iter_mut().filter(|m| !m.is_map_monster()) {
        assert!(m.source().is_none());
        m.check_lifetime(now + 1)?;
        assert_eq!(m.state_packet().state, 13);
    }
    Ok(())
}

/// 5D8CB0 同队非角色也受增益，异队、死亡目标和超出半径者排除。过门重置旧编号。
#[test]
fn summoner_aura_party() -> Result<()> {
    let (pvf, _, mut b, _) = placement_fixture(7106, 0, 60)?;
    let mut p = actor(&pvf, &[[48, 1]], false)?;
    let mut targets = vec![AuraActor {
        identity: OWNER,
        position: [0; 3],
        team: 0,
        excluded: false,
    }];
    for (i, (x, team, excluded)) in [
        (250, 0, false),
        (251, 0, false),
        (0, 1, false),
        (0, 0, true),
    ]
    .into_iter()
    .enumerate()
    {
        targets.push(AuraActor {
            identity: [2, i as u16],
            position: [x, 0, 0],
            team,
            excluded,
        });
    }
    let mut changes = crate::character::equipment_effects::AuraChanges::default();
    let mut read = |now, p: &mut PlayerCharacter, targets: &[AuraActor]| {
        changes.begin(targets);
        p.advance_summon_aura(
            now,
            targets[0],
            targets.iter().skip(1).copied(),
            &mut changes,
        );
        let mut result = vec![];
        changes.append_to(&mut result);
        result
    };
    let initial = read(0, &mut p, &targets);
    assert_eq!(
        initial
            .iter()
            .map(|(id, c)| (*id, c.kind, c.value))
            .collect::<Vec<_>>(),
        [
            ([2, 0], 4, 2.),
            ([2, 0], 31, 2.),
            ([2, 0], 5, 4.),
            ([2, 0], 32, 4.)
        ]
    );
    targets[1].position[0] += 1;
    assert_eq!(read(249, &mut p, &targets).len(), 4);
    assert!(read(250, &mut p, &targets).is_empty());
    targets[1].position[0] = 0;
    let mut high = actor(&pvf, &[[48, 10]], false)?;
    let ally = AuraActor {
        identity: [0x111, 22],
        ..targets[0]
    };
    let attack = high.runtime.skills.skills[&48].level_data(1, 10, None) as f32 * 0.1;
    for order in [true, false] {
        let mut both = crate::character::equipment_effects::AuraChanges::default();
        both.begin(&targets);
        let party = if order {
            [(&mut high, ally), (&mut p, targets[0])]
        } else {
            [(&mut p, targets[0]), (&mut high, ally)]
        };
        for (member, source) in party {
            member.advance_summon_aura(
                if order { 500 } else { 750 },
                source,
                targets.iter().skip(1).copied(),
                &mut both,
            );
        }
        let mut v = Vec::new();
        both.append_to(&mut v);
        // 等级十的半径还包含 251 处的第二只同队怪物。重叠区只出现一组，外圈单独生效。
        assert_eq!(v.len(), 8);
        for id in [[2, 0], [2, 1]] {
            let rows: Vec<_> = v
                .iter()
                .filter(|(target, _)| *target == id)
                .map(|(_, row)| row)
                .collect();
            assert_eq!(rows.len(), 4);
            assert_eq!(rows[0].value, attack);
        }
    }
    assert!(
        b.object_aura_changes(1000, &targets, std::iter::once(&mut p))
            .iter()
            .all(|(id, _)| *id != OWNER)
    );
    Ok(())
}

/// 5631F0 和 563460 的五套 CHR 武器系数与 EQU 另加技能等级分别验证。扫把只检查动作和表值。
#[test]
fn summoner_weapons_mastery() -> Result<()> {
    let (a, _, _, _) = placement_fixture(7106, 0, 60)?;
    let proof = evidence()?;
    let costs: Vec<[i32; 5]> = serde_json::from_value(proof["expenses"].clone())?;
    let levels: Vec<_> = proof["skills"]
        .as_object()
        .unwrap()
        .keys()
        .map(|k| [k.parse::<u8>().unwrap(), 1])
        .collect();
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let (_, doc) = dnf_pvf::character::Document::for_job(&a, 3)?;
    let mut p = actor(&a, &levels, false)?;
    let base = p.runtime.attributes.clone();
    for (kind, id) in [33023, 33324, 33622, 33925, 34236].into_iter().enumerate() {
        let mut b = rules.collect(
            &a,
            &catalog,
            3,
            &[EquippedItem {
                slot: 9,
                id,
                additional: 0,
                attribute: 0,
                durability: 1,
                look: 0,
                enchant: 0,
                enhance_type: 0,
                enhance_value: 0,
                avatar_sockets: vec![],
            }],
        )?;
        b.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&a, &levels, &b.common.skills)?;
        b.refresh_mastery(&mut p)?;
        let mut attrs = base.clone();
        b.apply(&mut attrs)?;
        p.change_weapon(&a, &doc, b.weapon_index()?)?;
        b.install_attacks(&mut p.runtime.resources);
        b.install_wear(&mut p.runtime, &doc)?;
        p.apply_growth_attributes(attrs)?;
        assert_eq!(p.getWeaponSubType(), kind as i32);
        assert_eq!(
            p.runtime.skills.skills[&25].level,
            1 + i32::from(id == 33925)
        );
        for &[skill, _, command, mp, cool] in costs.iter().filter(|v| v[1] == kind as i32) {
            let s = p.runtime.skills.skills.get_mut(&skill).unwrap();
            let mut owner = p.skill_environment.owner();
            s.command_advantage = command != 0;
            assert_eq!(
                s.mp_cost(1, Some(&mut owner))?,
                mp,
                "MP {skill} {id} {command}"
            );
            assert_eq!(
                s.cool_time(1, Some(&mut owner))?,
                cool,
                "CD {skill} {id} {command}"
            );
            s.command_advantage = false;
        }
        for skill in proof["summons"].as_array().unwrap() {
            let skill = skill.as_i64().unwrap() as i32;
            let s = &p.runtime.skills.skills[&skill];
            let args = vec![
                0,
                0,
                skill,
                500,
                s.static_data(4, None),
                s.static_data(3, None),
                4,
                4,
            ];
            p.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments: args,
                priority: 1,
                sent: true,
            })?;
            assert_eq!(
                p.runtime.movement.animation_rate,
                p.runtime.attributes.action_speed("[cast speed]")?
            );
            p.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments: vec![1, 500],
                priority: 1,
                sent: true,
            })?;
            assert_eq!(p.objects.skill_circle.take().unwrap().skill, skill);
            p.receive_state(&StateRequest {
                state: CharacterState::Standing,
                arguments: vec![],
                priority: 1,
                sent: true,
            })?;
        }
    }
    let fields = dnf_pvf::equipment::ItemFields::parse(
        &a.read("equipment/character/common/jacket/cloth/sht_ragcloth.equ")?,
    )?;
    let (selected, stats) =
        ArmorChange::for_item(&a, 3, 11, &fields, 0, |id| matches!(id, 108 | 187))?.unwrap();
    assert_eq!(selected, Some(108));
    assert!(stats.movement > 0. && stats.cast > 0.);
    Ok(())
}

/// 7412A3 已有可用卡西利亚斯时，冷却期间仍然可以提出追加指令。05 同步后不扣第二次资源。
#[test]
fn summoner_casillas_command() -> Result<()> {
    let (a, _, _, _) = placement_fixture(7106, 0, 60)?;
    for right in [true, false] {
        let mut p = actor(&a, &[[82, 1]], false)?;
        p.runtime.resources.facing = if right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        p.runtime
            .skills
            .skills
            .get_mut(&82)
            .unwrap()
            .set_cool_time(180000, 0);
        p.skill_environment.summoner.casillas = Some((true, -1));
        let resources = (p.runtime.hp.value, p.usage.mp.value);
        let status = p.shortcut_status(82, 0);
        assert_eq!((status.reason, status.mp), (None, 0));
        press(&mut p, 82)?;
        let q = p
            .runtime
            .pending_request()
            .context("missing second press")?
            .clone();
        assert_eq!(q.state, CharacterState::for_job(MageState::CasillasSword));
        assert_eq!(q.arguments, [i32::from(right)]);
        assert!(p.skill_environment.inventory.take_request().is_none());
        assert_eq!(resources, (p.runtime.hp.value, p.usage.mp.value));
        p.apply_local_notifications()?;
        let mut other = actor(&a, &[[82, 1]], true)?;
        other.runtime.resources.facing = p.runtime.resources.facing;
        other.receive_state(&q)?;
        assert_eq!(
            p.objects.casillas_command,
            Some([0, if right { 421 } else { 221 }, 230, i32::from(right)])
        );
        assert_eq!(p.objects.casillas_command, other.objects.casillas_command);
        let prepare = p.runtime.resources.motions.getCurrentAnimation().unwrap().0;
        for (now, stage) in [(100, 0), (300, 1), (700, 2), (920, 3), (1200, 4)] {
            p.skill_environment.summoner.casillas = Some((false, stage));
            p.update(now, &Default::default(), None)?;
            if stage < 4 {
                assert_eq!(
                    p.runtime.resources.motions.getCurrentAnimation().unwrap().0 == prepare,
                    stage < 2
                );
            }
        }
        assert_eq!(
            p.runtime
                .pending_request()
                .context("command did not end")?
                .state,
            CharacterState::Standing
        );
    }
    Ok(())
}

/// 上、下、前、技能和快捷栏均从真实按键进入 21。召唤并无附加蓄力，停顿只延迟一次。
#[test]
fn summoner_input_release() -> Result<()> {
    use crate::character::input::LogicalKey;
    let (a, _, _, _) = placement_fixture(7106, 0, 60)?;
    for command in [true, false] {
        for hold in [true, false] {
            let mut p = actor(&a, &[[21, 1]], false)?;
            let entries = &mut p.runtime.skill_input.entries;
            let i = entries.iter().position(|v| *v == Some(21)).unwrap();
            entries.swap(0, i);
            let b = &p.skill_environment.bindings;
            let [up, down, right, skill] = [
                LogicalKey::Up,
                LogicalKey::Down,
                LogicalKey::Right,
                LogicalKey::Skill,
            ]
            .map(|k| b.keys[&(k as i32)].key);
            let key = if command { skill } else { b.shortcuts[0] };
            let mut dev = crate::input::BindingInputContext::default();
            let mut casts = Vec::new();
            for now in (10..=1250).step_by(10) {
                dev.primary.set_key(up, command && now == 10);
                dev.primary.set_key(down, command && now == 30);
                dev.primary.set_key(right, command && now == 50);
                dev.primary.set_key(key, now == 70 || (hold && now > 70));
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut dev, &mut p.runtime, true);
                p.update(now, &held, None)?;
                if let Some(q) = p
                    .runtime
                    .pending_request()
                    .filter(|q| q.state == CharacterState::Casting)
                {
                    casts.push((now, q.arguments[0]));
                }
                p.apply_local_notifications()?;
                if now == 70 {
                    assert_eq!(p.runtime.casting.context("no Ador")?.skill, 21);
                }
                if hold && now == 150 {
                    p.runtime.pause_for_hit(100)?;
                }
                if p.objects.skill_circle.is_some() {
                    break;
                }
            }
            assert_eq!(
                casts,
                [(70, 0), (if hold { 670 } else { 570 }, 1)],
                "command={command} hold={hold}"
            );
            assert_eq!(p.objects.skill_circle.unwrap().request.index, 60007);
        }
    }
    Ok(())
}

/// 733BC0 只决定降落点。按原 OBJ 接口装入当前元素，检查跨所有者、边界和共用上限。
#[test]
fn summoner_media_and_limit() -> Result<()> {
    let (a, _, mut battle, party) = placement_fixture(7106, 0, 60)?;
    battle.install_control(11, Some(party), 0);
    let mut p = actor(&a, &[[21, 20], [22, 20], [23, 20]], false)?;
    let mut other = crate::passive_object::ObjectWorld::default();
    other.install_scene([0x111, 22], true, [].into());
    let def = std::sync::Arc::new(crate::passive_object::ObjectDefinition::load(&a, 23010)?);
    for x in [1, 411, 301, 341, 320, 642] {
        other.create_at_level(def.clone(), [x as f32, 230., 60.], true, 0, 1)?;
        let o = other.instances.last_mut().unwrap();
        o.attack
            .get_or_insert_with(Default::default)
            .elemental_properties = if x == 320 { [1].into() } else { [0].into() };
    }
    let mut summons = Summons::default();
    for (id, count) in [(21, 4), (22, 5), (21, 7), (23, 7)] {
        cast(&mut p, id)?;
        battle.deliver_skill_circles(&a, &mut p, &mut summons, 0, 0, 0, std::iter::once(&other))?;
        assert_eq!(summons.0.len(), count);
        battle.refresh_summon_counts(&mut p, &summons);
    }
    assert_eq!(
        summons.0.iter().map(|s| s.position[0]).collect::<Vec<_>>(),
        [341, 301, 411, 1, 320, 341, 301]
    );
    assert_eq!(other.instances.iter().filter(|o| !o.dead).count(), 6);
    assert!(summons.0.iter().all(|s| s.position[2] == 0));
    Ok(())
}

/// 单独检查魔杖 33655 的等级、上限、寿命以及卸下后的交付参数。
#[test]
fn summoner_rod_swap() -> Result<()> {
    let (a, _, _, _) = placement_fixture(7106, 0, 60)?;
    let levels = [[25, 1], [44, 1]];
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let w = EquippedItem {
        slot: 9,
        id: 33655,
        additional: 0,
        attribute: 0,
        durability: 1,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    for [skill, _] in levels {
        let mut p = actor(&a, &levels, false)?;
        let mut summons = Summons::default();
        let b = rules.collect(&a, &catalog, 3, std::slice::from_ref(&w))?;
        b.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&a, &levels, &b.common.skills)?;
        cast(&mut p, skill.into())?;
        let c = p.objects.skill_circle.as_ref().unwrap();
        assert_eq!(
            (c.options.flags[2], c.request.limit, c.request.duration),
            (2, 2, 260000)
        );
        let before = c.attack;
        p.create_skill_circle(&a, &mut summons, 0, 0, 0)?;
        summons.publish(&mut p.objects, &[OWNER], 0)?;
        let bare = rules.collect(&a, &catalog, 3, &[])?;
        bare.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&a, &levels, &bare.common.skills)?;
        summons.advance(1500, &[OWNER])?;
        p.refresh_skill_delivery(&mut summons)?;
        let after = summons.0[0].skill_parameters.unwrap();
        assert_ne!(before, after);
        let s = &p.runtime.skills.skills[&i32::from(skill)];
        assert_eq!(after[0], s.level_data(4, 1, None));
        cast(&mut p, skill.into())?;
        let c = p.objects.skill_circle.as_ref().unwrap();
        assert_eq!(
            (c.options.flags[2], c.request.limit, c.request.duration),
            (1, 1, 200000)
        );
    }
    Ok(())
}

/// 使用正式模式切换，按原表逐一检查独立等级和觉醒被动的 PvP 召唤寿命。
#[test]
fn summoner_duel() -> Result<()> {
    let (a, _, _, _) = placement_fixture(7106, 0, 60)?;
    let proof = evidence()?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    for mode in ["dungeon", "pvp"] {
        for passive in [0, 1] {
            let levels: Vec<_> = proof["skills"]
                .as_object()
                .unwrap()
                .keys()
                .map(|k| [k.parse::<u8>().unwrap(), 1])
                .filter(|&[id, _]| id != 75 || passive > 0)
                .collect();
            let mut p = actor(&a, &levels, false)?;
            if mode == "pvp" {
                p.install_pvp_skills(&a, &table, &[])?;
            }
            for row in proof["releases"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| r["mode"] == mode && r["passive"] == passive)
            {
                let id = row["skill"].as_i64().unwrap() as i32;
                p.runtime.resources.facing = if row["right"] == 1 {
                    MovementDirection::Right
                } else {
                    MovementDirection::Left
                };
                cast(&mut p, id)?;
                let c = p.objects.skill_circle.take().unwrap();
                let data = &proof["skills"][id.to_string()][mode]["first"];
                assert_eq!(
                    row["options"],
                    serde_json::json!([
                        c.options.flags[0],
                        c.options.flags[1],
                        c.options.flags[2],
                        c.request.duration
                    ]),
                    "{row}"
                );
                assert_eq!(row["target"], serde_json::json!(c.request.target), "{row}");
                assert_eq!(row["effect"], c.effect);
                assert_eq!(row["index"], c.request.index);
                assert_eq!(row["level"], c.request.level);
                assert_eq!(data[2], c.request.limit);
                assert_eq!(data[4], c.attack[0]);
            }
        }
    }
    Ok(())
}

/// 4EEE22 的缺料和在途请求均不能落到 HP 支付。准备中断、出手前介质消失、离房均不能留下待交付阵。
#[test]
fn summoner_interrupt_and_cleanup() -> Result<()> {
    let (a, _, mut b, party) = placement_fixture(7106, 0, 60)?;
    b.install_control(11, Some(party), 0);
    for (id, slot, item, amount) in [
        (44, 0, 0, 109),
        (46, 169, 3037, 2),
        (47, 169, 3037, 2),
        (82, 169, 3037, 6),
    ] {
        for blocked in [false, true] {
            let mut p = actor(&a, &[[id, 1]], false)?;
            if id == 47 {
                p.skill_environment.summoner.spirits.push(([2, 20], 60020));
            }
            p.skill_environment.inventory.refresh(blocked);
            p.skill_environment.inventory.observe(&Item {
                slot,
                id: item,
                additional: amount + u32::from(blocked),
                ..Default::default()
            });
            if item == 0 {
                p.skill_environment.inventory.observe(&Item {
                    slot: 1,
                    id: 0,
                    additional: 9999,
                    ..Default::default()
                });
            }
            let state = (p.runtime.hp.value, p.usage.mp.value);
            press(&mut p, id.into())?;
            assert!(
                !p.runtime
                    .pending_request()
                    .is_some_and(|q| q.state == CharacterState::Casting)
            );
            assert_eq!((p.runtime.hp.value, p.usage.mp.value), state);
            assert!(p.skill_environment.inventory.take_request().is_none());
        }
    }
    let mut p = actor(&a, &[[21, 1], [76, 1]], false)?;
    press(&mut p, 21)?;
    p.apply_local_notifications()?;
    assert!(p.runtime.casting.is_some());
    p.receive_state(&StateRequest {
        state: CharacterState::Standing,
        arguments: vec![],
        priority: 2,
        sent: true,
    })?;
    p.update(1200, &Default::default(), None)?;
    assert!(p.runtime.casting.is_none() && p.objects.skill_circle.is_none());
    let mut summons = Summons::default();
    cast(&mut p, 76)?;
    b.deliver_skill_circles(&a, &mut p, &mut summons, 0, 0, 1200, std::iter::empty())?;
    assert!(summons.0.is_empty() && p.objects.skill_circle.is_none());
    let mut receiver = actor(&a, &[[21, 20]], true)?;
    cast(&mut receiver, 21)?;
    assert!(receiver.objects.skill_circle.is_some());
    receiver.leave_room_objects(1200)?;
    assert!(receiver.objects.skill_circle.is_none() && receiver.objects.casillas_command.is_none());
    Ok(())
}
