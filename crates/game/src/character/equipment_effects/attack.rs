//! 4BBD4B、4BEB34 的装备虚函数先处理派生类，再由 58E3F0 分派普通条件。
use super::*;
use crate::character::movement::MovementDirection;
use crate::jobs::player::PlayerCharacter;
use dnf_protocol::peer::WarningData;
use dnf_protocol::peer::{SummonCircleData, SummonOptions};

/// 72BAC0 在 DDBD48..DDBD84 逐项比较技能号，不能用技能名判断。
pub(crate) const SUMMON_SKILLS: [i32; 15] = [21, 22, 23, 24, 25, 44, 45, 46, 47, 76, 77, 78, 79, 80, 82];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    ApophisSword,
    TrackingIceWave,
    ThunderBolt,
    CoreOfMadness,
    HoleOfMecaTaus,
}
impl Class {
    /// 5997B6 跳转表、59D446 构造分支分别安装 D41F1C 和 D4291C 的 +D0。
    fn factory(index: u32) -> Option<Self> {
        match index {
            27564 => Some(Self::ApophisSword),
            22125 => Some(Self::TrackingIceWave),
            36266 => Some(Self::ThunderBolt),
            20134 => Some(Self::CoreOfMadness),
            20132 => Some(Self::HoleOfMecaTaus),
            _ => None,
        }
    }
}
#[derive(Debug)]
struct Instance {
    class: Class,
    data: Vec<i32>,
    cooltime: i32,
    last: i32,
}
#[derive(Debug, Default)]
pub struct AttackInstances(Vec<Instance>);
#[derive(Debug, Clone, Copy)]
pub struct AttackWarning {
    pub header: WarningData,
    pub tracking: Option<[i32; 7]>,
}
impl Instance {
    /// 5A8735 和 5A9980 提供坐标与子对象参数，方向四继承预警朝向。
    fn warning(&self, target: [u16; 2], origin: [i32; 3], hit: [i32; 3]) -> Option<AttackWarning> {
        let (index, level, speed, [x, y, _], tracking) = match (self.class, self.data.as_slice()) {
            (Class::TrackingIceWave, [_, life, interval, reset, turn, speed, index, ..]) => (
                u16::try_from(*index).ok()?,
                0,
                80,
                origin,
                Some([
                    target[0].into(),
                    target[1].into(),
                    *life,
                    *speed,
                    *interval,
                    *reset,
                    *turn,
                ]),
            ),
            (Class::ThunderBolt, [_, ..]) => (10000, 10, 100, hit, None),
            _ => return None,
        };
        Some(AttackWarning {
            header: WarningData {
                index,
                level,
                speed,
                direction: 4,
                position: [x as i16, y as i16, 0],
            },
            tracking,
        })
    }
    /// 45A270 截止时刻仍在冷却内。5A872F 未抽中也经过 5A8886，5A997E 则直接返回。
    fn roll(&mut self, now: i32, random: &mut impl FnMut() -> u32) -> bool {
        if self.cooltime != -1 && self.last.wrapping_add(self.cooltime) >= now {
            return false;
        }
        let success = ((random() % 100) as i32) < self.data[0];
        if self.cooltime > 0 && (success || self.class == Class::TrackingIceWave) {
            self.last = now
        }
        success
    }
}
impl AttackInstances {
    /// 59A567 的跳转表经 59A5CA 安装 D4271C。5A97D1 只接受剑士的技能 76。
    pub(crate) fn skill_damage(job: u8, item: u32, data: &[i32]) -> Option<(i32, f32)> {
        match (job, Class::factory(item)?, data) {
            (0, Class::ApophisSword, [rate, ..]) => Some((76, *rate as f32)),
            _ => None,
        }
    }
    /// 重复快照保留 +898，新建实例时 465628 将其初始化为 -1。
    pub fn install(&mut self, catalog: &Catalog, worn: &[EquippedItem]) -> Result<()> {
        let mut next = Vec::new();
        let mut ordered = worn.iter().collect::<Vec<_>>();
        ordered.sort_by_key(|item| item.slot);
        for item in ordered {
            let Some(class) = Class::factory(item.id) else {
                continue;
            };
            let Some(p) = &catalog.get(item.id)?.parameters else {
                continue;
            };
            let last = self
                .0
                .iter()
                .find(|o| o.class == class)
                .map_or(-1, |o| o.last);
            next.push(Instance {
                class,
                last,
                data: p.int_data.clone(),
                cooltime: p.hardcoding_cooltime.unwrap_or(-1),
            });
        }
        self.0 = next;
        Ok(())
    }
    /// 5A89B0 查询 571010 的实际人数，再由 5A8B90 分别安装施放和攻击速度。
    pub fn party_changes(&self, count: usize, changes: &mut Vec<ChangeStatus>) {
        for instance in &self.0 {
            if let (Class::CoreOfMadness, [operation, base, step, ..]) =
                (instance.class, instance.data.as_slice())
            {
                let value = (f64::from(*base as f32 * 0.1)
                    + f64::from(*step) * f64::from(0.1f32) * count.max(1) as f64)
                    as f32;
                for kind in [12, 10] {
                    changes.push(ChangeStatus {
                        kind,
                        percent: *operation == 1,
                        value,
                    });
                }
            }
        }
    }
    /// 5A9A90 先抽取，5A9B20 再经 CNMage 的 72BAC0 检查 DDBD48 表。
    pub fn summon_skill(&self, job: u8, skill: i32, mut draw: impl FnMut() -> u32) -> bool {
        self.0.iter().any(|o| {
            o.class == Class::HoleOfMecaTaus
                && o.data
                    .first()
                    .is_some_and(|chance| ((draw() % 100) as i32) < *chance)
        }) && job == 3
            && SUMMON_SKILLS.contains(&skill)
    }
    /// 5A9B20 从已装入的技能实例取当前等级、静态列和等级列。收包端只校验，不抽取。
    pub fn extra_summon(
        &self,
        player: &mut PlayerCharacter,
        id: Option<i32>,
        received: Option<SummonCircleData>,
    ) -> Option<(summon::SummonRequest, SummonOptions)> {
        if player.skill_environment.job != 3
            || !self
                .0
                .iter()
                .any(|i| i.class == Class::HoleOfMecaTaus && !i.data.is_empty())
        {
            return None;
        }
        let r = &player.runtime;
        let owner = r.network_identity?;
        let right = r.resources.facing == MovementDirection::Right;
        let modifier = &mut player.skill_environment.modifier;
        for skill_id in SUMMON_SKILLS {
            if id.is_some_and(|n| n != skill_id) {
                continue;
            }
            let Some(s) = r.skills.skills.get(&skill_id).filter(|s| s.level > 0) else {
                continue;
            };
            let index = u16::try_from(s.static_data(2, Some(modifier))).ok()?;
            let level = u8::try_from(s.level_data(0, s.level, Some(modifier))).ok()?;
            let options = SummonOptions {
                flags: [
                    u8::from(s.static_data(6, Some(modifier)) == 1),
                    2,
                    s.level.try_into().ok()?,
                ],
                duration: s.level_data(3, s.level, Some(modifier)),
            };
            if received.is_some_and(|v| {
                v != SummonCircleData {
                    index,
                    level,
                    team: 0,
                    options,
                }
            }) {
                continue;
            }
            let dx = match s.static_data(0, Some(modifier)) {
                0 | 1 => 100,
                2 => s.static_data(5, Some(modifier)),
                _ => continue,
            };
            let [x, y, _] = r.position();
            return Some((
                summon::SummonRequest {
                    owner,
                    kind: dnf_pvf::summon::Kind::Monster,
                    index: index.into(),
                    level: level.into(),
                    right,
                    target: [
                        if right {
                            x.wrapping_add(dx)
                        } else {
                            x.wrapping_sub(dx)
                        },
                        y,
                        0,
                    ],
                    limit: 0,
                    duration: options.duration,
                },
                options,
            ));
        }
        None
    }
    /// 无派生攻击时免去遍历地图对象的成本。
    pub fn has_attack(&self) -> bool {
        self.0
            .iter()
            .any(|v| matches!(v.class, Class::TrackingIceWave | Class::ThunderBolt))
    }
    /// 攻击者控制端使用 92B830(0)，房间条件随机序号保持不变。
    pub fn attack(
        &mut self,
        target: [u16; 2],
        origin: [i32; 3],
        hit: [i32; 3],
        now: i32,
        damage_type: i16,
        mut random: impl FnMut() -> u32,
    ) -> Vec<AttackWarning> {
        self.0
            .iter_mut()
            .filter_map(|o| {
                // 5A9948 先读 +49E 覆盖，缺省时调用 4A6C80 查询帧的 DAMAGE TYPE。
                if o.class == Class::ThunderBolt && damage_type != 1 {
                    return None;
                }
                let w = o.warning(target, origin, hit)?;
                o.roll(now, &mut random).then_some(w)
            })
            .collect()
    }
    /// 收包按已穿戴实例重建完整字节，不用收到的速度、时长和索引构造任意对象。
    pub fn verify(&self, data: &[u8], position: [i16; 3]) -> Option<AttackWarning> {
        let point = position.map(i32::from);
        let target = if data.len() == 52 {
            [
                i32::from_le_bytes(data[24..28].try_into().ok()?)
                    .try_into()
                    .ok()?,
                i32::from_le_bytes(data[28..32].try_into().ok()?)
                    .try_into()
                    .ok()?,
            ]
        } else {
            [0; 2]
        };
        self.0
            .iter()
            .filter_map(|o| o.warning(target, point, point))
            .find(|w| {
                w.header.position == position
                    && match w.tracking {
                        Some(words) => data == w.header.with_tracking(words),
                        None => data == w.header.encode(),
                    }
            })
    }
}
