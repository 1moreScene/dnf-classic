//! 角色输入、收发、换段、换装和同帧中止走同一份本地 PVF。
use super::*;
use crate::{
    character::runtime_resources::ActionOutput, input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, ObjectMessage};
use dnf_pvf::KeyMaterial;

/// 用于无障碍落碑和控制端、接收端的逐帧测试。
struct Pair {
    local: PlayerCharacter,
    remote: PlayerCharacter,
    map: CNRDMap,
    device: BindingInputContext,
}

impl Pair {
    /// 只在内存中准备已学技能和施法消耗。
    fn new(pvf: &Archive, skills: &[[u8; 2]]) -> Result<Self> {
        let make = |controlled| -> Result<PlayerCharacter> {
            let mut p = PlayerCharacter::load_job(pvf, 0, [500., 200., 0.], 0, 0, 60, 2)?;
            p.runtime.network_identity = Some([0x111, 22]);
            p.install_skills(pvf, skills)?;
            let entries = &mut p.runtime.skill_input.entries;
            let slot = entries
                .iter()
                .position(|e| *e == Some(skills[0][0].into()))
                .context("技能栏")?;
            entries.swap(0, slot);
            p.runtime.controlling = controlled;
            p.objects.remote = !controlled;
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 73,
                    id: 3037,
                    additional: 9998,
                    ..Default::default()
                });
            Ok(p)
        };
        Ok(Self {
            local: make(true)?,
            remote: make(false)?,
            device: Default::default(),
            map: CNRDMap {
                tiles: vec![vec![[0; 14]; 80]; 30],
                extended_tiles: vec![],
                virtual_movable_area: vec![],
                passive_objects: vec![],
            },
        })
    }

    /// 逻辑键和快捷键通过实际按键采样，接收端只处理已解码的通知。
    fn step(
        &mut self,
        now: i32,
        shortcut: bool,
        keys: &[LogicalKey],
    ) -> Result<Vec<PassiveObjectHeader>> {
        let p = &mut self.local;
        let b = &mut p.skill_environment.bindings;
        self.device.primary.set_key(b.shortcuts[0], shortcut);
        for key in [
            LogicalKey::Jump,
            LogicalKey::Attack,
            LogicalKey::Left,
            LogicalKey::Right,
            LogicalKey::Skill,
            LogicalKey::Up,
        ] {
            self.device
                .primary
                .set_key(b.keys[&(key as i32)].key, keys.contains(&key));
        }
        let held = b.sample(&mut self.device, &mut p.runtime, true);
        p.update(now, &held, Some(&self.map))?;
        self.remote
            .update(now, &Default::default(), Some(&self.map))?;
        let mut out = vec![];
        p.apply_notifications(Some(&mut out))?;
        p.skill_environment.inventory.take_request();
        p.objects.publish_creations(1, &mut out)?;
        let mut created = vec![];
        for msg in out {
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                created.push(PassiveObjectHeader::decode(&msg.body)?);
                assert!(self.remote.receive_mastery_object(&msg.body, 1, now)?);
            } else if let Some(packet) = ObjectMessage::decode(&msg, [0; 2], [0x111, 22], |_| None)?
            {
                assert!(
                    self.remote
                        .receive_object(packet, 1, &self.map, &mut None)?
                );
            }
        }
        Ok(created)
    }
}

/// 读取游戏实际版本的技能和动画文档。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )
}

/// 用测试修正记录区分暗之亲和首次创建的数值和封印解除每次重查的目标编号。
#[test]
fn ghost_revision_passive_refresh() -> Result<()> {
    use crate::character::equipment::EquipmentBonuses;
    use crate::skill::{SkillDataSource, SkillModification};
    let a = archive()?;
    let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 0, 0, 60, 2)?;
    let base = p.runtime.attributes.clone();
    let mut mastery = EquipmentBonuses::default();
    let levels = [[29, 1], [35, 1], [5, 1], [25, 1], [36, 1], [41, 1], [77, 1]];
    let modifier = &mut p.skill_environment.modifier;
    // 这两项是试验注入的槽位数据，不指称原版有此装备。
    for (skill, amount) in [(29, 3), (35, 77 - 5)] {
        modifier.slots[9].equipment.push(SkillModification {
            job: 0,
            skill,
            index: 0,
            operation: 0,
            amount,
            source: SkillDataSource::StaticData,
            mode: 14,
        });
    }
    for (i, learned) in [levels.as_slice(), &levels[..], &levels[1..], &levels[..]]
        .into_iter()
        .enumerate()
    {
        if i == 1 {
            p.skill_environment.modifier.slots[9].equipment.clear();
        }
        p.install_skills(&a, learned)?;
        mastery.refresh_mastery(&mut p)?;
        let mut attributes = base.clone();
        mastery.apply(&mut attributes)?;
        let delta =
            |name: &str| -> Result<i32> { Ok(attributes.integer(name)? - base.integer(name)?) };
        assert_eq!(delta("[dark resistance]")?, if i == 2 { 0 } else { 23 });
        assert_eq!(delta("[light resistance]")?, if i == 2 { 0 } else { -10 });
        let level = |id| p.runtime.skills.skills[&id].level;
        assert_eq!(
            [5, 25, 36, 41, 77].map(level),
            if i == 0 {
                [1, 2, 2, 2, 2]
            } else {
                [2, 2, 2, 2, 1]
            }
        );
    }
    Ok(())
}

/// 强制月光斩只在学到 83 后取消普通攻击。满月斩的末段不再开放攻击和月光斩指令。
#[test]
fn ghost_revision_moonlight_cancel() -> Result<()> {
    let pvf = archive()?;
    for (cancel, full) in [(false, false), (true, false), (true, true)] {
        let mut skills = vec![[77, 1]];
        if cancel {
            skills.push([83, 1]);
        }
        if full {
            skills.push([80, 1]);
        }
        let mut p = Pair::new(&pvf, &skills)?;
        p.step(10, false, &[LogicalKey::Attack])?;
        assert_eq!(p.local.runtime.action.state, Action::NormalAttack);
        assert_eq!(p.local.runtime.skills.skills[&77].enabled_for_state, cancel);
        p.step(20, true, &[])?;
        if !cancel {
            assert_eq!(p.local.runtime.action.state, Action::NormalAttack);
            continue;
        }
        let mut stages = vec![];
        let mut request_once = None;
        for now in (30..=2300).step_by(10) {
            let r = &p.local.runtime;
            if r.action.state == Action::Standing {
                break;
            }
            assert_eq!(r.action.state.job::<State>(), Some(State::MoonlightSlash));
            let (body, _) = r.resources.current_motion().context("月光斩动作")?;
            let index = body.index;
            assert_eq!(r.skills.skills[&77].enabled_for_state, index != 65);
            assert_eq!(r.checker.commands[r.bindings.attack].enabled, index != 65);
            if stages.last() != Some(&index) {
                stages.push(index);
            }
            let attack = index != 65
                && r.resources
                    .motions
                    .motion_snapshot()
                    .is_some_and(|m| m.frame >= 3)
                && request_once != Some(index);
            if attack {
                request_once = Some(index);
            }
            p.step(now, false, if attack { &[LogicalKey::Attack] } else { &[] })?;
        }
        assert_eq!(stages, if full { vec![61, 62, 65] } else { vec![61, 62] });
        assert_eq!(p.local.runtime.action.state, Action::Standing);
    }
    Ok(())
}

/// 满蓄后再过 200 毫秒才变色。动作释放时退色，跨过第 3 帧只发声一次。
#[test]
fn ghost_revision_charge() -> Result<()> {
    let pvf = archive()?;
    for (command, release) in [(false, 20), (true, 1100), (false, 1100)] {
        let mut p = Pair::new(&pvf, &[[5, 8], [6, 6]])?;
        let mut full_at = None;
        let mut tinted = false;
        let mut followup = [false; 2];
        for now in (10..=2100).step_by(10) {
            if command && now == 400 {
                // 试验在蓄力中途增大技能 6 的时间列。原 79469A 必须继续使用进入时的时长。
                for side in [&mut p.local, &mut p.remote] {
                    side.skill_environment.modifier.slots[9].equipment.push(
                        crate::skill::SkillModification {
                            job: 0,
                            skill: 6,
                            index: 1,
                            operation: 0,
                            amount: 1000,
                            source: crate::skill::SkillDataSource::StaticData,
                            mode: 14,
                        },
                    );
                }
            }
            let keys: &[LogicalKey] = if command && now < release {
                &[LogicalKey::Up, LogicalKey::Skill]
            } else {
                &[]
            };
            p.step(now, !command && now < release, keys)?;
            for (index, side) in [&p.local, &p.remote].into_iter().enumerate() {
                followup[index] |= side.runtime.action.state.job::<State>()
                    == Some(State::HardAttack)
                    && side
                        .runtime
                        .resources
                        .current_motion()
                        .is_some_and(|(m, _)| m.index == 17);
                let mut effects = side
                    .objects
                    .effects
                    .iter()
                    .filter(|e| e.path.contains("hardattackfullcharge"));
                if let Some(e) = effects.next() {
                    full_at.get_or_insert(now);
                    assert!(e.path.ends_with("2.ani") && e.independent);
                    let second = effects.next().context("缺少蓄满层")?;
                    assert!(second.path.ends_with("1.ani") && second.independent);
                    assert_eq!(second.position, e.position);
                }
                if let Some(at) = full_at {
                    if now < at + 190 || now >= release {
                        assert!(side.effects.motion_color.is_none());
                    } else if now == at + 300 {
                        let [red, green, blue, alpha] =
                            side.effects.motion_color.context("满蓄色")?;
                        assert_eq!([red, blue, alpha], [255, green, 255]);
                        assert!((220..225).contains(&green));
                        tinted = true;
                    }
                }
            }
        }
        assert_eq!(tinted, release > 20);
        assert_eq!(followup, [release > 20; 2]);
        for side in [&p.local, &p.remote] {
            let count = side
                .runtime
                .resources
                .outputs
                .iter()
                .filter(|o| matches!(o,ActionOutput::SoundResource(v) if v=="GHOSTSLASH_CRY"))
                .count();
            assert_eq!(count, 1);
        }
    }
    Ok(())
}

/// 三段依次不按方向、按前、按后。核对独立爆炸的位置、朝向与不重复创建。
#[test]
fn ghost_revision_kalla_finish() -> Result<()> {
    let pvf = archive()?;
    for facing in [Direction::Left, Direction::Right] {
        let mut p = Pair::new(&pvf, &[[82, 1]])?;
        let (front, back) = if facing == Direction::Right {
            (LogicalKey::Right, LogicalKey::Left)
        } else {
            (LogicalKey::Left, LogicalKey::Right)
        };
        for side in [&mut p.local, &mut p.remote] {
            side.runtime.resources.facing = facing;
        }
        let mut previous = 0;
        let mut motions = vec![];
        let mut first = [None, None];
        for now in (10..=5500).step_by(10) {
            let keys: &[LogicalKey] = match previous {
                71 => std::slice::from_ref(&front),
                72 => std::slice::from_ref(&back),
                _ => &[],
            };
            p.step(now, matches!(now, 10 | 1800), keys)?;
            for (index, side) in [&p.local, &p.remote].into_iter().enumerate() {
                let r = &side.runtime;
                let exp = side
                    .objects
                    .effects
                    .iter()
                    .filter(|e| e.path.contains("kalla/exp"))
                    .collect::<Vec<_>>();
                if let Some(e) = exp.first() {
                    let (at, position) = *first[index].get_or_insert((now, r.position()));
                    if now == at {
                        assert_eq!(exp.len(), 4);
                    }
                    assert!(exp.len() <= 4);
                    assert!(exp.iter().all(|e| e.independent
                        && e.right == (facing == Direction::Right)
                        && e.position
                            == [
                                position[0] + if e.right { 89 } else { -89 },
                                position[1],
                                position[2] + 96
                            ]));
                    assert_eq!(e.position[2], 96);
                }
            }
            let r = &p.local.runtime;
            if r.action.state.job::<State>() != Some(State::Kalla) {
                continue;
            }
            let index = r.resources.current_motion().context("终结动作")?.0.index;
            if index == previous {
                continue;
            }
            motions.push(index);
            previous = index;
            let mut layers = p
                .local
                .effects
                .animations
                .iter()
                .filter(|a| a.attached && a.path.contains("kalla/finish"))
                .map(|a| a.layer)
                .collect::<Vec<_>>();
            layers.sort();
            assert_eq!(
                layers,
                if index == 73 {
                    vec![-3, -2, -1, 1, 2, 3]
                } else {
                    vec![-1, 1, 2, 3]
                },
                "动作 {index}"
            );
            let axis = &r.movement.axes[0].parameters;
            assert_eq!(
                (axis.straight_speed, axis.acceleration),
                match index {
                    71 => (100, -300),
                    72 => (200, -300),
                    _ => (0, 0),
                }
            );
            assert_eq!(
                p.remote.runtime.movement.axes[0].parameters.straight_speed,
                0
            );
        }
        assert_eq!(motions, [70, 71, 72, 73]);
        assert!(first.iter().all(Option::is_some));
    }
    Ok(())
}

/// 公共拾取已取得本帧的攻击键时，卡洛不得覆盖它。
#[test]
fn ghost_revision_pickup() -> Result<()> {
    let mut p = Pair::new(&archive()?, &[[82, 1]])?;
    for now in (10..=1800).step_by(10) {
        if now == 1800 {
            p.local.runtime.pickup_target = Some(12);
        }
        p.step(
            now,
            now == 10,
            if now == 1800 {
                &[LogicalKey::Attack]
            } else {
                &[]
            },
        )?;
    }
    assert!(p.local.runtime.common_skills.active(82));
    assert_eq!(p.local.runtime.action.state, Action::PickUp);
    Ok(())
}

/// 准备、出手共用施法动作，逐端验证普通攻击、破霸体、自然收招以及独立装备覆盖。
#[test]
fn ghost_revision_tombstone_armor() -> Result<()> {
    use crate::combat::defense_response::DefenseResponse;
    let pvf = archive()?;
    let mut attacker = Pair::new(&pvf, &[[44, 1]])?;
    attacker.step(10, false, &[LogicalKey::Attack])?;
    let normal = attacker.local.runtime.resources.motions.attack.clone();
    assert!(normal.reacts_to_hit(true) && normal.ignore_super_armor == 0);
    let defense = DefenseResponse { kind: 0, damage_percent: 100 };
    for (skill, preparing, armor) in [(44, true, false), (30, false, false), (44, false, true)] {
        let mut pair = Pair::new(&pvf, &[[skill, 1]])?;
        for now in (10..=1500).step_by(10) {
            pair.step(now, now == 10, &[])?;
            if pair.local.runtime.casting.is_some_and(|c| (c.phase == CastingPhase::Preparing) == preparing) {
                break;
            }
        }
        for side in [&pair.local, &pair.remote] {
            let r = &side.runtime;
            assert_eq!(r.casting.context("未进入施法")?.phase == CastingPhase::Preparing, preparing);
            assert_eq!(r.resources.motions.frame_damage_type(), 0);
            assert_eq!(r.shows_super_armor(), armor);
        }
        let r = &mut pair.local.runtime;
        let hp = r.hp.value;
        r.apply_hit_damage(&normal, 1)?;
        r.receive_hit_reaction(&normal, defense, Direction::Left, 0, false)?;
        assert_eq!(r.hp.value, hp - 1);
        if armor {
            assert!(r.pending_request().is_none());
            let mut breaker = normal.clone();
            breaker.ignore_super_armor = 1;
            r.receive_hit_reaction(&breaker, defense, Direction::Left, 0, false)?;
        }
        let interrupt = r.pending_request().cloned().context("缺少受击请求")?;
        assert!(matches!(interrupt.state, Action::Damage | Action::Knockback));
        pair.local.apply_local_notifications()?;
        pair.remote.receive_state(&interrupt)?;
        for side in [&pair.local, &pair.remote] {
            assert!(!side.runtime.shows_super_armor());
            assert_eq!(side.runtime.resources.motions.object_damage_type(), None);
        }
    }

    // 自然收招时保留独立的 CNSuperArmor，装备附加到期后不残留技能覆盖。
    let mut pair = Pair::new(&pvf, &[[44, 1]])?;
    let mut equipment = crate::character::equipment_effects::buff::EquipmentBuffs::default();
    for now in (10..=4400).step_by(10) {
        pair.step(now, now == 10, &[])?;
        if now == 1500 {
            assert!(pair.local.runtime.shows_super_armor());
            equipment.apply("superarmor", now, 4410 - now);
            equipment.sync(&mut pair.local, &pvf, now)?;
        }
    }
    assert_eq!(pair.local.runtime.action.state, Action::Standing);
    assert!(pair.local.runtime.shows_super_armor());
    assert!(!pair.remote.runtime.shows_super_armor());
    pair.step(4410, false, &[])?;
    assert!(!pair.local.runtime.shows_super_armor());
    Ok(())
}

/// 雨区登记创建时的技能等级，首次落碑与跳跃请求同帧时仍须核对最后一次生成。
#[test]
fn ghost_revision_tombstone() -> Result<()> {
    let pvf = archive()?;
    for cancel_first in [false, true] {
        let mut p = Pair::new(&pvf, &[[44, 6]])?;
        let mut started = false;
        let mut count = 0;
        for now in (10..=2400).step_by(10) {
            let cancel = started && cancel_first && count == 0;
            for h in p.step(
                now,
                now == 10,
                if cancel { &[LogicalKey::Jump] } else { &[] },
            )? {
                assert_eq!(h.parameter, 6);
                if h.index == 20014 {
                    started = true;
                    for side in [&mut p.local, &mut p.remote] {
                        side.runtime.skills.skills.get_mut(&44).unwrap().level = 1;
                    }
                } else if h.index == 20015 {
                    count += 1;
                    for side in [&p.local, &p.remote] {
                        let skill = &side.runtime.skills.skills[&44];
                        let o = side
                            .objects
                            .instances
                            .iter()
                            .find(|o| o.peer_id == Some(h.identity))
                            .context("缺失墓碑")?;
                        let atk = o.attack.as_ref().context("墓碑攻击")?;
                        assert_eq!(atk.damage as i32, skill.level_data(3, 6, None));
                        assert_eq!(atk.active_status[0].level, skill.level_data(4, 6, None));
                    }
                }
            }
            for side in [&p.local, &p.remote] {
                let r = &side.runtime;
                let releasing = r.casting.is_some_and(|cast| cast.skill == 44 && cast.phase == CastingPhase::Casting);
                assert_eq!(r.shows_super_armor(), releasing, "now={now}");
            }
        }
        if cancel_first {
            assert_eq!(count, 1);
            assert_eq!(p.local.runtime.action.state, Action::Standing);
        } else {
            assert!(count > 1);
        }
    }
    Ok(())
}
