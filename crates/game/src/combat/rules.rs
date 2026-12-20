//! 原 EtcParameter 和 CreatureCommon 的公共数值装载，不依赖任何职业。
use super::damage::DamageRules;
use anyhow::{Result, ensure};
use dnf_pvf::{
    Archive,
    parameter::{CreatureCommonDocument, EtcParameterDocument},
};

impl DamageRules {
    /// 原 44BCB0、531C20 的来源路径；不从另一份同名备用文件或测试夹具取游戏参数。
    pub fn load(archive: &Archive) -> Result<Self> {
        let parameters = EtcParameterDocument::parse(&archive.read("etc/etcparameter.etc")?)?;
        let creature =
            CreatureCommonDocument::parse(&archive.read("creature/common/creaturecommon.cre")?)?;
        Self::from_documents(&parameters, &creature)
    }
    /// 按原 19 个全局槽安装；未写入的五组 PvP 槽保留原零初始化，暴击和浮动开关取原静态初始化。
    pub fn from_documents(
        parameters: &EtcParameterDocument,
        creature: &CreatureCommonDocument,
    ) -> Result<Self> {
        let values = parameters.damage_formula_constants()?;
        // 独立伤害公式片段可不含决斗场声明。入房时要求两项齐全，残缺声明在加载时直接报错。
        let has_pvp_table = parameters.declarations.iter().any(|d| {
            matches!(d.tag.as_str(), "[PVP equalization]" | "[PVP skill damage equalization rate]")
        });
        let mut output = Self {
            pvp_equalization: has_pvp_table
                .then(|| parameters.pvp_equalization().map(std::sync::Arc::new))
                .transpose()?,
            physical_strength_divisor: values[0],
            strength_addition_divisor: values[1],
            physical_defense_level_coefficient: values[2],
            vitality_subtraction_divisor: values[3],
            physical_variance_base: values[4],
            physical_variance_per_level: values[5],
            magical_intelligence_divisor: values[6],
            intelligence_addition_divisor: values[7],
            magical_defense_level_coefficient: values[8],
            spirit_subtraction_divisor: values[9],
            magical_variance_base: values[10],
            magical_variance_per_level: values[11],
            elemental_base: values[12],
            base_critical_multiplier: 1.5,
            disable_variance: false,
            independent_power: creature.damage_constants()?,
            pvp_aerial_reduction: 0.0,
            pvp_hp_thresholds: [0.0; 5],
            pvp_hp_reductions: [0.0; 5],
        };
        for declaration in parameters.pvp_defense_bonuses() {
            ensure!(
                declaration.values.len() >= 3,
                "incomplete [pvp defense bonus]"
            );
            output.pvp_aerial_reduction = declaration.values[0].float()?;
            declaration.values[1].integer()?;
            declaration.values[2].integer()?;
            let mut at = 3;
            for index in 0..5 {
                // 原读取失败仍返回零并先写入当前槽，再检查成功标记。
                output.pvp_hp_thresholds[index] = declaration
                    .values
                    .get(at)
                    .map(|value| value.integer())
                    .transpose()?
                    .unwrap_or(0) as f32;
                if at == declaration.values.len() {
                    break;
                }
                at += 1;
                output.pvp_hp_reductions[index] = declaration
                    .values
                    .get(at)
                    .map(|value| value.float())
                    .transpose()?
                    .unwrap_or(0.0);
                if at == declaration.values.len() {
                    break;
                }
                at += 1;
            }
            // 原第五组以后只继续读取整数，不覆盖数组，也不按浮点对继续读取。
            for value in &declaration.values[at..] {
                value.integer()?;
            }
        }
        Ok(output)
    }
}
