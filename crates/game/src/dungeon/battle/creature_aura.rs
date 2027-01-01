//! 889D90、891FC0 使用与装备相同的 CNRDAuraModule 扫描场景。对象由各自的宠物持有。
use super::*;
use crate::character::equipment_effects::{AuraActor, CNRDAuraModule};
use crate::creature::skill_value;
use dnf_pvf::equipment::{ChangeStatus, CreatureSkillInfo, ItemAura, change_status as stat};
use std::collections::BTreeSet;

pub struct CreatureAura {
    pub start: i32,
    pub end: i32,
    pub diameter: i32,
    pub concert: bool,
    pub launched: bool,
    field: CNRDAuraModule,
    second: Option<ChangeStatus>,
    provoke_ms: i32,
    provoked: BTreeSet<[u16; 2]>,
}

impl CreatureAura {
    /// 889B15、891A0C 按种类读两种不同的能力。等级插值仍由 534F30 共用。
    pub fn begin(
        species: u32,
        tier: usize,
        info: &CreatureSkillInfo,
        level: i32,
        owner: i32,
        now: i32,
    ) -> Result<Option<Self>> {
        if !matches!((species, tier), (37 | 38, 1) | (39 | 40, 0)) {
            return Ok(None);
        }
        let value = |i| skill_value(info, tier, i, level, owner).context("missing CRE aura value");
        let concert = tier == 1;
        let (radius, change, second, provoke_ms, duration) = if concert {
            let kind = if species == 37 {
                stat::PHYSICAL_CRITICAL
            } else {
                stat::MAGICAL_CRITICAL
            };
            (
                value(3)?,
                ChangeStatus {
                    kind,
                    percent: false,
                    value: value(1)? as f32,
                },
                Some(ChangeStatus {
                    kind: stat::MOVE_SPEED,
                    percent: true,
                    value: value(2)? as f32,
                }),
                value(0)? * 1000,
                0x3cf0,
            )
        } else {
            let kind = if species == 39 {
                stat::STRENGTH
            } else {
                stat::INTELLIGENCE
            };
            (
                value(0)? / 2,
                ChangeStatus {
                    kind,
                    percent: false,
                    value: value(1)? as f32,
                },
                None,
                0,
                0x7530,
            )
        };
        let end = now.wrapping_add(duration);
        Ok(Some(Self {
            start: now,
            end,
            diameter: if concert { radius * 2 } else { value(0)? },
            concert,
            launched: !concert,
            field: CNRDAuraModule::new(ItemAura { radius, change }, None, Some(end)),
            second,
            provoke_ms,
            provoked: Default::default(),
        }))
    }

    /// 892291、889383 都要求经过时间严格超过期限才回到待机。
    pub fn ended(&self, now: i32) -> bool {
        now.wrapping_sub(self.end) > 0
    }

    /// 5E41C0 的间隔 250 毫秒，与 5E5090 进入、离开共同决定本次投影。挑衅只在第一次进入生效。
    pub fn project(
        &mut self,
        battle: &mut Battle,
        now: i32,
        source: AuraActor,
        party: &[AuraActor],
        out: &mut Vec<([u16; 2], ChangeStatus)>,
    ) -> Result<()> {
        if source.excluded || !self.launched || self.ended(now) {
            return Ok(());
        }
        let scanned = self.field.scan_relation(now, source, party, 250, false);
        for &target in &self.field.members {
            out.push((target, self.field.aura.change.clone()));
            if let Some(extra) = &self.second {
                out.push((target, extra.clone()));
            }
        }
        if scanned && self.concert {
            for m in &mut battle.monsters {
                if m.active()
                    && m.hp > 0
                    && !m.acknowledged
                    && m.info.monster_type == 0
                    && !crate::global::object::IsHellMonster(m)
                    && m.team() != source.team
                    && crate::character::equipment_effects::object_in_range(
                        source.position,
                        m.position(),
                        self.field.aura.radius,
                    )
                    && self.provoked.insert(m.identity())
                {
                    m.creature_provoke(source.identity, source.position, now, self.provoke_ms)?;
                }
            }
        }
        Ok(())
    }
}
