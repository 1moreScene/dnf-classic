//! 女枪 39、41、62 和 71 使用与男枪相同的实际装备、场景、动作输入与宽屏重绘。
use super::*;

/// 只将本角色独有的转职技能加入实际学习表，手炮、附加列和施放材料由共用 setup 装配。
pub(super) fn setup(learned: &mut Vec<[u8; 2]>) {
    learned.extend([[44, 1], [93, 1], [97, 1]]);
}

#[derive(Default)]
pub(super) struct Stages(pub(super) std::collections::BTreeMap<&'static str, i32>);

/// 728B2F 生效后的原 EQU 按 2800 层选择 Waiting ANI，撤下时不再向绘制器提交。
fn vision(p: &PlayerCharacter) -> bool {
    p.runtime
        .resources
        .motions
        .temporary_equipment
        .layers_at("[waiting motion]", 0)
        .any(|v| v.0 == 2800 && v.3.contains("/at_custom/skill_subweaponstuckdown/"))
}

impl Stages {
    /// 以实际满蓄附层为松键时机，换装备、替换技能表或受击停顿都不沿用固定毫秒数。
    pub(super) fn holding(&self, skill: i32) -> bool {
        match skill {
            39 => !self.0.contains_key("charged"),
            71 => !self.0.contains_key("full"),
            _ => false,
        }
    }

    /// 首次显示指定动作层或攻击框才抓帧。持续观测至最后一份攻击物件注销、临时 EQU 撤下。
    pub(super) fn observe(&mut self, skill: i32, p: &PlayerCharacter) -> bool {
        let has = |suffix: &str| {
            p.effects
                .animations
                .iter()
                .any(|v| v.attached && v.path.ends_with(suffix))
        };
        let object = |index| {
            p.objects
                .instances
                .iter()
                .find(|o| o.definition.index == index)
        };
        let stage = match skill {
            39 if has("/atfirechargeeffect.ani") => "recoil",
            39 if object(22017)
                .is_some_and(|o| o.attack_enabled && !o.attack_boxes().is_empty()) =>
            {
                "laser"
            }
            39 if has("/laserriflefullcharge1.ani") => "charged",
            39 if has("/atchargingeffect.ani") => "charging",
            39 if has("/laserrifleeffect/atfrontrapid1a.ani") => "draw",
            62 if p.runtime.action.state == CharacterState::Buff => "vision-cast",
            62 if vision(p) => "vision",
            62 if self.0.contains_key("vision") => "vision-end",
            71 if has("/bodyready1.ani") => "ready",
            71 if has("/bodyfullcharge.ani") => "full",
            71 if has("/bodycharge.ani") => "charge",
            71 if object(22237).is_some_and(|o| {
                o.received_state == Some(4) && o.attack_enabled && !o.attack_boxes().is_empty()
            }) =>
            {
                "explosion"
            }
            71 if has("/bodyshoot1.ani") => "shoot",
            _ => return false,
        };
        if self.0.contains_key(stage) {
            return false;
        }
        self.0.insert(stage, p.runtime.resources.now_ms);
        true
    }

    /// 角色回复站立后仍检查潜能爆发的原始期限，不用固定技能时长停表。
    pub(super) fn pending(&self, skill: i32) -> bool {
        skill == 62 && !self.0.contains_key("vision-end")
    }

    /// 每个阶段必须实际经过即将送入渲染器的动画或物件。
    pub(super) fn check(&self, skill: i32) {
        let required: &[&str] = match skill {
            39 => &["draw", "charging", "charged", "laser", "recoil"],
            62 => &["vision-cast", "vision", "vision-end"],
            71 => &["ready", "charge", "full", "shoot", "explosion"],
            _ => return,
        };
        for &name in required {
            assert!(
                self.0.contains_key(name),
                "missing {name} for {skill}: {:?}",
                self.0
            );
        }
    }
}

/// 两种激光炮状态、潜能爆发的 EQU、X-1 球体和爆炸在左右朝向分别经完整与局部绘制。
#[test]
fn at_launcher_laser_render() -> Result<()> {
    replay_profile(5, &[(39, false), (62, false), (71, false)], None, true)
}
