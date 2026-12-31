//! 真实手炮 EQU 和转职技能，复用男女枪手的宽屏、裁剪及增量重绘对照。
use super::*;
#[path = "launcher/hits_test.rs"]
mod hits;
#[path = "launcher/touch_test.rs"]
mod touch;

/// 材料只放背包，由技能使用逻辑决定是否消耗。
pub(super) fn setup(p: &mut PlayerCharacter, learned: &mut Vec<[u8; 2]>) {
    learned.extend([
        [21, 5],
        [34, 1],
        [52, 5],
        [36, 5],
        [39, 5],
        [40, 5],
        [41, 1],
        [45, 5],
        [62, 5],
        [71, 5],
        [73, 5],
        [75, 5],
    ]);
    if p.skill_environment.job == 5 {
        super::at_launcher_laser::setup(learned);
    } else {
        learned.extend([[54, 1], [65, 1]]);
    }
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 10,
            ..Default::default()
        });
}

/// 仅主按键保持按下。蓄力结束及 PTL 分离仍取角色、物件自己的时钟。
pub(super) fn pressed(skill: i32, t: i32) -> bool {
    match skill {
        36 => t < 1300,
        39 | 71 | 73 | 75 => t < 1800,
        _ => false,
    }
}

/// 对照发射或爆炸时刻，选点技能另存准星阶段。
pub(super) fn focus(skill: i32, p: &PlayerCharacter) -> bool {
    let has = |id| p.objects.instances.iter().any(|o| o.definition.index == id);
    match skill {
        36 => has(22204),
        39 => has(22017),
        40 => has(22203),
        45 => p.objects.instances.iter().any(|o| {
            o.definition.index == 22206 && o.animation_path().ends_with("/cloud_dodge.ani")
        }),
        54 => p
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 22211 && o.attack_enabled),
        62 => p.runtime.action.state == CharacterState::Buff,
        71 => has(22237),
        73 => has(22238),
        75 => p
            .objects
            .instances
            .iter()
            .any(|o| o.definition.index == 22241 && o.received_state == Some(3)),
        _ => false,
    }
}

/// 十个技能分别新建左右朝向的角色和场景，共用一次 PVF、装备表和 NPK 索引加载。
#[test]
fn gunner_launcher_render_wide() -> Result<()> {
    let cases = [12, 36, 39, 40, 45, 54, 62, 71, 73, 75].map(|skill| (skill, false));
    // 默认覆盖全部技能。只在排查个别回放时筛选，拒绝未登记的编号和空列表。
    if let Some(selected) = std::env::var_os("DNF_LAUNCHER_SKILLS") {
        let selected = selected
            .into_string()
            .map_err(|_| anyhow::anyhow!("技能编号编码错误"))?;
        let ids = selected
            .split(',')
            .map(|v| v.trim().parse::<i32>())
            .collect::<Result<Vec<_>, _>>()?;
        anyhow::ensure!(
            !ids.is_empty() && ids.iter().all(|id| cases.contains(&(*id, false))),
            "回放技能编号无效"
        );
        let subset: Vec<_> = cases
            .into_iter()
            .filter(|(id, _)| ids.contains(id))
            .collect();
        return replay_profile(2, &subset, None, true);
    }
    replay_profile(2, &cases, None, true)
}
