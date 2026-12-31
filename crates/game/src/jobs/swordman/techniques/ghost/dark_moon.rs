//! 暗月降临。施法者只在出手时查询一次范围，接收端按本次 1A 的完整双标识分派。
use crate::global::object::IsMyControlObject;
use super::*;
use crate::jobs::common::AreaChange;
use dnf_protocol::peer::SkillTargetPacket;

const SKILL: i32 = 30;

/// 79EDC5..79EEB9 的挂接顺序、层号及 AD7B20 的缩放范围。
pub(super) const LAYERS: [(&str, i32, bool); 5] = [
    ("mooncurtain_floor", -3, true),
    ("mooncurtain_eff_under", -2, false),
    ("mooncurtain_under", -1, true),
    ("mooncurtain_eff_upper", 1, false),
    ("mooncurtain_upper", 2, true),
];

#[derive(Default)]
pub(super) struct Moon {
    pending: bool,
    radius: i32,
    values: [i32; 3],
    awaiting_targets: bool,
}

impl Moon {
    /// 7866F5..78682E 以队伍相等与否选择正负。FD63D8 的第 6 类只保留一份。
    fn apply(&self, r: &mut CharacterRuntime, target: [u16; 2], ally: bool) -> Result<()> {
        let [duration, bonus, penalty] = self.values;
        let amount = if ally { bonus } else { -penalty };
        let effect = AreaChange {
            reduction: None,
            target,
            skill: SKILL,
            kind: 6,
            change: ChangeStatus::from_parts("dark resistance", false, false, amount as f32),
            start: r.resources.now_ms,
            duration,
            // 7867F8 的 6 留在栈上作 +5C 分类。7867FA 的 1 才是 BAC6E0 的图像索引。
            icon: 1,
            sound: "BUFF_MOONCURTAIN",
        };
        if r.network_identity.is_none() || r.network_identity == Some(target) {
            effect.apply_to(r, true)?;
        } else {
            r.common_skills.area_changes.push(effect);
        }
        Ok(())
    }
}

impl Techniques {
    /// 79EE74 将静态列 1 先整除二，DECF48 是单精度的 1/181。
    pub(super) fn begin_moon(
        &mut self,
        res: &CharacterResources,
        fx: &mut PlayerEffects,
        v: &mut Values<'_>,
    ) -> Result<()> {
        let radius = v.fixed(SKILL, 1) / 2;
        let scale = radius as f32 * (1.0_f32 / 181.);
        for (name, layer, resize) in LAYERS {
            self.attach(res, fx, name, layer, [0; 2])?;
            let anim = &mut fx.animations[self.layers[name]];
            anim.ground = layer == -3;
            if resize {
                anim.animation.setImageRate([scale; 2]);
            }
        }
        self.ghost.moon = Moon {
            pending: true,
            radius,
            values: [0, 1, 2].map(|c| v.level(SKILL, c)),
            awaiting_targets: false,
        };
        Ok(())
    }

    /// 79EEC0 仅控制端产生 1A。4EA230 的最后三项是 0、-1、0，不要求可抓取或限定离地高度。
    pub(in super::super) fn emit_moon(
        &mut self,
        r: &mut CharacterRuntime,
        world: &ObjectWorld,
    ) -> Result<()> {
        let moon = &mut self.ghost.moon;
        if !std::mem::take(&mut moon.pending) {
            return Ok(());
        }
        if !IsMyControlObject(r) {
            // 79EEC0 只有控制端执行范围查询，另一端等待相同施放的 1A。
            moon.awaiting_targets = true;
            return Ok(());
        }
        let Some(owner) = r.network_identity else {
            moon.apply(r, Default::default(), true)?;
            return Ok(());
        };
        let mut targets = world.collect_area(owner, r.position(), moon.radius, true, |c, ally| {
            Some((c.network?, ally))
        });
        // 单人无场景快照时仍有施法者本人。场景内已有的对象保持原顺序。
        if !targets.iter().any(|&(id, _)| id == owner) && !r.hp.dead {
            targets.push((owner, true));
        }
        for &(id, ally) in &targets {
            moon.apply(r, id, ally)?;
        }
        r.common_skills.area_packet = Some(SkillTargetPacket {
            identity: owner,
            skill: SKILL as u8,
            targets: targets.into_iter().map(|(id, _)| id).collect(),
        });
        Ok(())
    }

    /// 78669E..78682E 按本次 1A 查找现存身份和队伍。传输期间收招或变化的位置不改变名单。
    pub(crate) fn receive_moon(
        &mut self,
        r: &mut CharacterRuntime,
        world: &ObjectWorld,
        modifier: &mut SkillModifierChain,
        packet: SkillTargetPacket,
    ) -> Result<bool> {
        let moon = &mut self.ghost.moon;
        if !moon.awaiting_targets
            || IsMyControlObject(r)
            || r.network_identity != Some(packet.identity)
            || i32::from(packet.skill) != SKILL
            || !packet.targets.contains(&packet.identity)
        {
            return Ok(false);
        }
        let mut recipients = BTreeMap::new();
        for &id in &packet.targets {
            if recipients.insert(id, None).is_some() {
                return Ok(false);
            }
        }
        // 4EA614..4EA661 逐个跳过已离开房间的身份。一次遍历只取这份通知中的对象。
        let mut team = None;
        for target in world.action_scene() {
            let Some(id) = target.network else { continue };
            if let Some(entry) = recipients.get_mut(&id) {
                if matches!(target.kind, crate::action::Kind::Passive(_)) {
                    return Ok(false);
                }
                *entry = Some(target.team);
                if id == packet.identity {
                    team = target.team;
                }
            }
        }
        let mut v = Values { skills: &r.skills, modifier };
        moon.values = [0, 1, 2].map(|column| v.level(SKILL, column));
        for id in packet.targets {
            if id == packet.identity {
                moon.apply(r, id, true)?;
            } else if let Some(other) = recipients[&id] {
                moon.apply(r, id, team == other)?;
            }
        }
        moon.awaiting_targets = false;
        Ok(true)
    }
}

/// 7867F8 的分类 6 只替换旧暗抗。受体同时持有本职 30 号召唤兽跟随，其属性和时钟保持独立。
#[test]
fn dark_moon_same_number() -> Result<()> {
    use crate::jobs::player::PlayerCharacter;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut p = PlayerCharacter::load_job(&a, 0, [0.; 3], 1, 0, 60, 2)?;
    let mut other = PlayerCharacter::load_job(&a, 3, [0.; 3], 1, 0, 60, 0)?;
    p.install_skills(&a, &[[30, 3]])?;
    other.install_skills(&a, &[[30, 1]])?;
    let target = [0x111, 22];
    p.runtime.network_identity = Some([0x111, 11]);
    other.runtime.network_identity = Some(target);
    for (state, arguments) in [(Action::Buff, vec![30, 1]), (Action::Standing, vec![])] {
        other.receive_state(&StateRequest { state, arguments, priority: 1, sent: true })?;
    }
    let skill = &p.runtime.skills.skills[&SKILL];
    let moon = Moon {
        values: [0, 1, 2].map(|col| crate::global::skill::GetLevelData(skill, col, skill.level, None)),
        ..Default::default()
    };
    let own_clock = other.runtime.common_skills.effect_clock(30, 0);
    assert!(own_clock.is_some());
    for (ally, value) in [(true, 9.), (false, -15.)] {
        moon.apply(&mut p.runtime, target, ally)?;
        let effect = p.runtime.common_skills.area_changes.pop().unwrap();
        effect.apply(&mut other.runtime)?;
        let c = &other.runtime.common_skills;
        assert_eq!(c.changes().filter(|v| v.kind == 22).map(|v| v.value).collect::<Vec<_>>(), [value]);
        assert_eq!(c.effect_clock(30, 0), own_clock);
        assert_eq!(c.status_changes(0).map(|(v, _, _)| v.kind).collect::<Vec<_>>(), [5, 32, 3]);
    }
    other.disenchant()?;
    assert!(!other.runtime.common_skills.changes().any(|v| v.kind == 22));
    Ok(())
}
