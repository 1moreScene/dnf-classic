//! 七个强制和起身回旋踢，使用真实穿戴、同帧输入采样及本地通知消费。
use super::*;
use crate::character::equipment::EquipmentRules;
use dnf_protocol::player::EquippedItem;
use dnf_pvf::{character::Document, equipment::Catalog};

const WEAPONS: [u32; 5] = [31090, 31337, 31951, 32257, 31709];
const CANCEL: [(u8, u8, GunnerState, &[i32]); 7] = [
    (3, 86, GunnerState::Windmill, &[3]),
    (4, 84, GunnerState::AerialKnee, &[4]),
    (6, 19, GunnerState::TryTread, &[]),
    (7, 18, GunnerState::FastKnee, &[]),
    (12, 16, GunnerState::SubWeapon, &[12, 0]),
    (14, 25, GunnerState::AerialKnee, &[14]),
    (47, 85, GunnerState::NormalAttackSkill, &[1, 47]),
];

struct Fixture {
    job: u8,
    archive: Archive,
    doc: Document,
    rules: EquipmentRules,
    catalog: Catalog,
}

impl Fixture {
    /// 同一份原始 PVF 为五种枪提供装备、动作和技能声明。
    fn load(job: u8) -> Result<Self> {
        let archive = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let (_, doc) = Document::for_job(&archive, job)?;
        let catalog = Catalog::load_runtime(&archive)?;
        let rules = EquipmentRules::load(&archive)?;
        Ok(Self {
            job,
            archive,
            doc,
            rules,
            catalog,
        })
    }

    /// 独立角色避免前一组的冷却、连按、射击阶段和指令历史污染下一组。
    fn equipped(
        &self,
        kind: usize,
        skill: u8,
        passive: u8,
        learned: bool,
    ) -> Result<PlayerCharacter> {
        let id = WEAPONS[kind];
        let worn = EquippedItem {
            slot: 9,
            id,
            durability: 1,
            look: id,
            additional: 0,
            attribute: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let worn = [worn];
        let mut gear = self
            .rules
            .collect(&self.archive, &self.catalog, self.job, &worn)?;
        let mut p =
            PlayerCharacter::load_job(&self.archive, self.job, [300., 300., 0.], 0, 0, 60, 0)?;
        p.runtime.network_identity = Some([0x111, 10000]);
        p.objects.install_scene([0x111, 10000], false, [].into());
        let mut rows = CANCEL.map(|(active, _, _, _)| [active, 5]).to_vec();
        if learned {
            rows.push([passive, 1]);
        }
        gear.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(&self.archive, &rows, &gear.common.skills)?;
        gear.refresh_mastery(&mut p)?;
        gear.apply(&mut p.runtime.attributes)?;
        p.change_weapon(&self.archive, &self.doc, gear.weapon_index()?)?;
        gear.install_attacks(&mut p.runtime.resources);
        gear.install_motion_layers(&self.archive, &self.catalog, &mut p.runtime.resources)?;
        EquipmentRules::install_worn_weapon_data(&self.catalog, &worn, &mut p)?;
        p.refresh_attributes()?;
        p.runtime.skill_input.entries[0] = Some(i32::from(skill));
        p.update(0, &Default::default(), None)?;
        p.apply_local_notifications()?;
        assert_eq!(p.getWeaponSubType(), kind as i32);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert_eq!(
            p.runtime
                .skills
                .skills
                .get(&i32::from(passive))
                .is_some_and(|s| s.level > 0),
            learned
        );
        Ok(p)
    }
}

#[derive(Clone, Copy)]
enum Press {
    Attack,
    Skill,
    Release,
}

/// 通过设备和角色绑定产生真实按键边沿。保留待发的 05 供调用方核对，再由本地通知执行。
fn sample(
    p: &mut PlayerCharacter,
    keys: &mut BindingInputContext,
    now: i32,
    press: Press,
) -> Result<()> {
    let bindings = &mut p.skill_environment.bindings;
    keys.primary
        .set_key(bindings.keys[&5].key, matches!(press, Press::Attack));
    keys.primary
        .set_key(bindings.shortcuts[0], matches!(press, Press::Skill));
    let held = bindings.sample(keys, &mut p.runtime, true);
    p.update(now, &held, None)
}

/// 真实按 X 进入普通拔枪，松 X 后在相同帧点按快捷键。关闭强制时保持普攻且不消耗 MP。
#[test]
fn gunner_common_cancel_inputs_five_weapons() -> Result<()> {
    common_cancel_inputs(2)
}

/// 女枪手使用自己的职业技能和装备修正。
#[test]
fn at_gunner_common_cancel_inputs_five_weapons() -> Result<()> {
    common_cancel_inputs(5)
}

/// 同一输入序列对比两个职业各自的转换与扣费。
fn common_cancel_inputs(job: u8) -> Result<()> {
    let fixture = Fixture::load(job)?;
    for (kind, weapon) in WEAPONS.into_iter().enumerate() {
        for (skill, passive, job_state, args) in CANCEL {
            for learned in [false, true] {
                let mut p = fixture.equipped(kind, skill, passive, learned)?;
                let mut keys = BindingInputContext::default();
                let case =
                    format!("weapon={weapon} skill={skill} cancel={passive} learned={learned}");
                sample(&mut p, &mut keys, 1, Press::Attack)?;
                let first = p
                    .runtime
                    .pending_request()
                    .context("X did not request a normal attack")?;
                assert_eq!(first.state, CharacterState::NormalAttack, "{case}");
                assert_eq!(first.arguments, [0], "{case}");
                p.apply_local_notifications()?;
                sample(&mut p, &mut keys, 11, Press::Release)?;
                p.apply_local_notifications()?;
                assert_eq!(
                    p.runtime.action.state,
                    CharacterState::NormalAttack,
                    "{case}"
                );
                assert_eq!(
                    p.runtime.skills.skills[&i32::from(skill)].IsCommandEnable(),
                    learned,
                    "{case}"
                );
                let before = p.usage.mp.value;
                sample(&mut p, &mut keys, 21, Press::Skill)?;
                let expected = CharacterState::for_job(job_state);
                let request = p.runtime.pending_request();
                if learned {
                    let request =
                        request.unwrap_or_else(|| panic!("missing cancel request {case}"));
                    assert_eq!(request.state, expected, "{case}");
                    assert_eq!(request.arguments.as_slice(), args, "{case}");
                } else {
                    assert!(!request.is_some_and(|r| r.state == expected), "{case}");
                }
                p.apply_local_notifications()?;
                // 70CE6D 把 28 [1,47] 重写成普通射击，须同时核对上面的原请求和实际扣费。
                let actual = if learned && skill != 47 {
                    expected
                } else {
                    CharacterState::NormalAttack
                };
                assert_eq!(p.runtime.action.state, actual, "{case}");
                if learned {
                    assert!(p.usage.mp.value < before, "{case}");
                } else {
                    assert_eq!(p.usage.mp.value, before, "{case}");
                }
            }
        }
    }
    Ok(())
}

/// 只注入受击起点，两名角色经相同恢复时钟在首次开放帧分别按 X 或回旋快捷键。
#[test]
fn gunner_rising_windmill_inputs_five_weapons() -> Result<()> {
    rising_windmill_inputs(2)
}

/// 女枪手使用自己的职业技能和装备修正。
#[test]
fn at_gunner_rising_windmill_inputs_five_weapons() -> Result<()> {
    rising_windmill_inputs(5)
}

/// 同一输入序列对比两个职业各自的转换与扣费。
fn rising_windmill_inputs(job: u8) -> Result<()> {
    let fixture = Fixture::load(job)?;
    let expected = CharacterState::for_job(GunnerState::Windmill);
    for (kind, weapon) in WEAPONS.into_iter().enumerate() {
        for attack in [false, true] {
            let mut players = [
                fixture.equipped(kind, 3, 8, false)?,
                fixture.equipped(kind, 3, 8, true)?,
            ];
            for p in &mut players {
                p.receive_state(&StateRequest {
                    state: CharacterState::Damage,
                    arguments: vec![4, 2, 0, 0, 0],
                    priority: 0,
                    sent: false,
                })?;
            }
            let case = format!("weapon={weapon} attack={attack}");
            let mut opened = false;
            for now in (1..1001).step_by(10) {
                for p in &mut players {
                    p.update(now, &Default::default(), None)?;
                }
                assert!(
                    !players[0].runtime.skills.skills[&3].IsCommandEnable(),
                    "{case}"
                );
                if players[1].runtime.skills.skills[&3].IsCommandEnable() {
                    for (i, p) in players.iter_mut().enumerate() {
                        assert_eq!(p.runtime.action.state, CharacterState::Damage, "{case}");
                        let before = p.usage.mp.value;
                        let press = if attack { Press::Attack } else { Press::Skill };
                        sample(p, &mut BindingInputContext::default(), now, press)?;
                        let requested = p
                            .runtime
                            .pending_request()
                            .is_some_and(|r| r.state == expected && r.arguments == [3]);
                        assert_eq!(requested, i == 1, "{case}");
                        p.apply_local_notifications()?;
                        assert_eq!(p.runtime.action.state == expected, i == 1, "{case}");
                        if i == 1 {
                            assert!(p.usage.mp.value < before, "{case}");
                        } else {
                            assert_eq!(p.usage.mp.value, before, "{case}");
                        }
                    }
                    opened = true;
                    break;
                }
                for p in &mut players {
                    p.apply_local_notifications()?;
                }
            }
            assert!(opened, "missing recovery window {case}");
        }
    }
    Ok(())
}
