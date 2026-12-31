//! 女机械师 95 G系扩张。6FE040 的改装次数随角色保存，三个形态共用，攻击在实际创建时重取。
use crate::global::motion::{GetAccel, GetUniformVelocity};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::{
    numeric::truncate_i32,
    skill::{SkillCollection, SkillValueModifier},
};

/// 704A31 初始化 +3B10。原计数不随 S0 饱和，只有每次读倍率时才限幅。
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct GExtension {
    changes: i32,
}

impl GExtension {
    /// 6FE040 从本职业技能实例读取有效等级。L3 预读下次费用，其它列使用已完成次数。
    fn rate(
        &self,
        skills: &SkillCollection,
        owner: &mut impl SkillValueModifier,
        column: i32,
    ) -> f64 {
        let Some(skill) = GetSkill(skills, 95).filter(|s| s.level > 0) else {
            return 1.;
        };
        let changes = self.changes.wrapping_add(i32::from(column == 3));
        let count = changes.min(GetIntData(skill, 0, Some(owner)));
        if count == 0 {
            return 1.;
        }
        // D161C0 为单精度 0.001，6FE0E6、6FE110 加减前不将乘积写回单精度。
        let delta =
            f64::from(GetLevelData(skill, column, skill.level, Some(owner)).wrapping_mul(count))
                * f64::from(0.001_f32);
        if column < 2 { 1. + delta } else { 1. - delta }
    }

    /// 70B8C0、72B3F0 将 80/81 的下次 MP 倍率单精度入表，56328C 继续处理武器和指令。
    fn set_mp(skills: &mut SkillCollection, rate: f32) {
        for id in [80, 81] {
            if let Some(skill) = skills.skills.get_mut(&id) {
                skill.mp_cost_rate = rate.max(0.);
            }
        }
    }

    /// 71890D、71895E、718A3E、718B1E 在施法完成后、控制席分流前调用。同形态再按键不经过此处。
    pub(crate) fn on_cast(
        &mut self,
        skills: &mut SkillCollection,
        owner: &mut impl SkillValueModifier,
        initial: bool,
    ) {
        self.changes = if initial {
            0
        } else {
            self.changes.wrapping_add(1)
        };
        let rate = self.rate(skills, owner, 3) as f32;
        Self::set_mp(skills, rate);
    }

    /// 71ABC5 在三种主对象均注销后调用；初次未改装的 0 不经过原版的正数清理分支。
    pub(crate) fn on_removed(&mut self, skills: &mut SkillCollection) {
        if self.changes > 0 {
            self.changes = -1;
            Self::set_mp(skills, 1.);
        }
    }

    /// 700053、7001D3、7007A2 修正目标形态 S2。由创建方从旧形态的累计时间扣除。
    pub(crate) fn duration(
        &self,
        skills: &SkillCollection,
        owner: &mut impl SkillValueModifier,
        extension_ms: i32,
    ) -> i32 {
        truncate_i32(f64::from(extension_ms) * self.rate(skills, owner, 0))
    }

    /// 6FFE80、7003B7、7009B7 在两个关联技能加成后修正含基础 100 的倍率，先于攻击列相乘。
    pub(crate) fn attack(
        &self,
        skills: &SkillCollection,
        owner: &mut impl SkillValueModifier,
        percent: i32,
    ) -> i32 {
        truncate_i32(f64::from(percent) * self.rate(skills, owner, 1))
    }

    /// 700C60 改装完成时才对 79 S3 生效，不改变初次召唤的技能冷却。
    pub(crate) fn cooldown(
        &self,
        skills: &SkillCollection,
        owner: &mut impl SkillValueModifier,
        interval_ms: i32,
    ) -> i32 {
        truncate_i32(f64::from(interval_ms) * self.rate(skills, owner, 2))
    }

    /// 725AF4 改回 G-1 时以 79 L5 单独扣 MP，此处不经过 80/81 的武器或指令倍率。
    pub(crate) fn return_mp(
        &self,
        skills: &SkillCollection,
        owner: &mut impl SkillValueModifier,
        amount: i32,
    ) -> i32 {
        truncate_i32(f64::from(amount) * self.rate(skills, owner, 3))
    }
}

/// 66ECE3、670C25、67255F 使用同一吸合时长，和 G-0 瞄准起始时间相同。
pub(crate) const G0_ASSEMBLE_MS: i32 = 0x96;

/// 66E166、670BCD、67250A 按原坐标和朝向取得三种机体的吸合终点。
pub(crate) fn g0_destination([x, y, z]: [i32; 3], right: bool) -> [i32; 3] {
    [
        x.wrapping_add(if right { 40 } else { -40 }),
        y,
        z.wrapping_add(86),
    ]
}

/// 66E1C0、66FE70、671CC1 均经 BC7430，末参数为零，即按时间反向取样加速。
pub(crate) fn g0_position(from: [i32; 3], to: [i32; 3], elapsed: i32) -> [i32; 3] {
    std::array::from_fn(|axis| {
        GetAccel(
            from[axis] as f32,
            to[axis] as f32,
            elapsed,
            G0_ASSEMBLE_MS,
            false)
    })
}

/// 66E2AA、6701EE、671B7C 通过 AD7F30 提交白色渐亮覆盖层。主体的透明度保持独立。
pub(crate) fn g0_overlay(elapsed: i32) -> Option<(i16, [u8; 4])> {
    let alpha = GetUniformVelocity(0., 255., elapsed, G0_ASSEMBLE_MS);
    (alpha != 0).then_some((2, [255, 255, 255, alpha as u8]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill::{
        CNRDSkill, SkillDataSource, SkillDataTables, SkillModification, SkillModifierChain,
        SkillOwner,
    };
    use anyhow::Result;
    use dnf_pvf::{Archive, skill::SkillDocument};

    /// 同一组起点和角色坐标经原 66E166 指令在左右两个方向测得。
    #[test]
    fn at_mechanic_gseries_g0_coordinates() {
        for right in [false, true] {
            let from = [270, 215, 130];
            let end = g0_destination([300, 210, 2], right);
            assert_eq!(end, [if right { 340 } else { 260 }, 210, 88]);
            assert_eq!(g0_position(from, end, 0), from);
            assert_eq!(
                g0_position(from, end, 75),
                [if right { 287 } else { 267 }, 213, 119]
            );
            assert_eq!(g0_position(from, end, 150), end);
            assert_eq!(g0_overlay(0), None);
            assert_eq!(g0_overlay(75), Some((2, [255, 255, 255, 127])));
        }
    }

    /// 从实际 PVF 各自装入地下城或决斗场的四份技能表，所有者修正照常生效。
    fn load(a: &Archive, level: i32, mode: i32) -> Result<(SkillCollection, SkillModifierChain)> {
        let mut skills = SkillCollection::default();
        for (id, name) in [(79, "g1"), (80, "g2"), (81, "g3"), (95, "gextension")] {
            let doc = SkillDocument::parse(&a.read(&format!("skill/atgunner/{name}.skl"))?)?;
            let mut skill = CNRDSkill::new(
                id,
                SkillDataTables::from_document(&doc, 5, mode.try_into()?)?,
            );
            skill.set_learned_level(if id == 95 { level } else { 1 });
            skills.skills.insert(id, skill);
        }
        Ok((
            skills,
            SkillModifierChain {
                job: 5,
                mode,
                slots: Default::default(),
                ai: None,
            },
        ))
    }

    /// 使用 tests/test_at_mechanic_gseries.py 中同一组 x86 消费点，观察延时、倍率和两种消耗。
    fn sample(
        ext: &GExtension,
        skills: &SkillCollection,
        owner: &mut SkillModifierChain,
    ) -> (i32, i32, i32, i32, f32) {
        let g1 = &skills.skills[&79];
        let g2 = &skills.skills[&80];
        let g3 = &skills.skills[&81];
        let extension = crate::global::skill::GetIntData(g2, 2, Some(owner));
        let percent =
            100 + crate::global::skill::GetLevelData(g1, 3, g1.level, Some(owner)) + crate::global::skill::GetLevelData(g3, 3, g3.level, Some(owner));
        let interval = crate::global::skill::GetIntData(g1, 3, Some(owner));
        let amount = crate::global::skill::GetLevelData(g1, 5, g1.level, Some(owner));
        assert_eq!(g2.mp_cost_rate, g3.mp_cost_rate);
        (
            (15000 - ext.duration(skills, owner, extension)).max(0),
            ext.attack(skills, owner, percent),
            ext.cooldown(skills, owner, interval),
            ext.return_mp(skills, owner, amount),
            g2.mp_cost_rate,
        )
    }

    /// 对照原 CPU 的单精度常数取整、PVP 覆盖、MP 登记时机以及注销恢复。
    #[test]
    fn at_mechanic_gseries_extension() -> Result<()> {
        let a = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &Default::default(),
        )?;
        for (level, count, mode, expected) in [
            (0, 1, 0, (5000, 110, 5000, 40, 1.)),
            (1, 1, 0, (4960, 110, 4979, 39, 0.996)),
            (1, 4, 0, (4840, 111, 4919, 39, 0.99)),
            (10, 1, 0, (4640, 113, 4819, 38, 0.952)),
            (10, 5, 0, (3200, 126, 4099, 35, 0.88)),
            (10, 9, 0, (3200, 126, 4099, 35, 0.88)),
            (10, 1, 4, (9820, 113, 4819, 38, 0.952)),
        ] {
            let (mut skills, mut owner) = load(&a, level, mode)?;
            let mut ext = GExtension::default();
            ext.on_cast(&mut skills, &mut owner, true);
            if level == 1 {
                assert_eq!(skills.skills[&80].mp_cost_rate, 0.998);
            }
            for _ in 0..count {
                ext.on_cast(&mut skills, &mut owner, false);
            }
            assert_eq!(sample(&ext, &skills, &mut owner), expected);
            ext.on_removed(&mut skills);
            assert_eq!(skills.skills[&80].mp_cost_rate, 1.);
            assert_eq!(skills.skills[&81].mp_cost_rate, 1.);
        }
        Ok(())
    }

    /// 修改静态及等级列后继续通过技能消耗、装备、附加效果和指令优惠计算。
    #[test]
    fn at_mechanic_gseries_modified() -> Result<()> {
        let a = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &Default::default(),
        )?;
        let (mut skills, mut owner) = load(&a, 10, 0)?;
        let passive = &mut skills.skills.get_mut(&95).unwrap().data;
        passive.static_data[0] = 2;
        for (column, value) in passive.level_info.iter_mut().zip([15, 23, 37, 48]) {
            column[9] = value;
        }
        let mut ext = GExtension::default();
        ext.on_cast(&mut skills, &mut owner, true);
        ext.on_cast(&mut skills, &mut owner, false);
        assert_eq!(
            sample(&ext, &skills, &mut owner),
            (4850, 112, 4814, 36, 0.904)
        );
        for _ in 0..2 {
            ext.on_cast(&mut skills, &mut owner, false);
        }
        assert_eq!(
            sample(&ext, &skills, &mut owner),
            (4700, 115, 4629, 36, 0.904)
        );
        let rule = SkillModification {
            job: 5,
            skill: 95,
            index: 1,
            operation: 0,
            amount: 1,
            source: SkillDataSource::LevelInfo,
            mode: 0,
        };
        owner.slots[0].equipment.push(SkillModification {
            source: SkillDataSource::StaticData,
            index: 0,
            ..rule.clone()
        });
        owner.slots[0].appendage.push(rule);
        // 计数已超过旧上限。装备提升 S0 后立即使用三次，下一次登记前的 MP 倍率不变。
        assert_eq!(ext.attack(&skills, &mut owner, 110), 117);
        let g2 = skills.skills.get_mut(&80).unwrap();
        let mut cost = SkillOwner {
            skill_mp_multiplier: 1.,
            weapon_multipliers: [1., 1., 1.1, 1.],
            cool_time_multiplier: 1.,
            modifier: &mut owner,
        };
        // 女枪 80 的 [skill command advantage] 第二项为 MP 优惠，普通快捷键不扣这一项。
        assert_eq!(g2.mp_cost(-1, Some(&mut cost))?, 39);
        g2.command_advantage = true;
        assert_eq!(g2.mp_cost(-1, Some(&mut cost))?, 38);
        ext.on_cast(&mut skills, &mut owner, false);
        assert_eq!(skills.skills[&80].mp_cost_rate, 0.856);
        Ok(())
    }
}
