//! 上挑攻击资料和帧生命周期探针；只在 probe 构建中使用 JSON 作为批量用例边界。
use anyhow::Result;
use dnf_game::{
    attack::AttackInfo,
    jobs::swordman::upper_slash::{
        UpperSlashAnimation, UpperSlashArmorState, UpperSlashEffectState, UpperSlashEnvironment,
        UpperSlashState,
    },
    skill::{CNRDSkill, SkillDataSource, SkillDataTables, SkillValueModifier},
};
use dnf_pvf::{Archive, KeyMaterial, skill::SkillDocument};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    row: [i32; 4],
    weapon_kind: i32,
    operations: Vec<Operation>,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Operation {
    Update {
        frame: i32,
        weapon_kind: i32,
        finished: bool,
    },
    Leave,
}
#[derive(Default)]
struct Environment {
    calls: Vec<Value>,
    finished: bool,
}
impl SkillValueModifier for Environment {
    /// 参数修改钩子使用原列编号，在该探针中保持值不变并检查调用次序。
    fn modify(&mut self, value: i32, index: i32, source: SkillDataSource, skill: i32) -> i32 {
        assert_eq!(source, SkillDataSource::LevelInfo);
        assert_eq!(skill, 46);
        self.calls.push(json!(["read", index]));
        value
    }
}
impl UpperSlashEnvironment for Environment {
    /// 输出精确 f32 位模式，避免显示十进制精度掩盖武器缩放差异。
    fn set_effect_scale(&mut self, animation: UpperSlashAnimation, scale: f32) -> Result<()> {
        self.calls.push(json!([
            "scale",
            format!("{animation:?}"),
            scale.to_bits(),
            scale.to_bits()
        ]));
        Ok(())
    }
    /// 两个参数均保留，不能把第二项当作不存在。
    fn set_super_armor(&mut self, enabled: bool, parameter: bool) -> Result<()> {
        self.calls.push(json!(["armor", enabled, parameter]));
        Ok(())
    }
    /// 同时检查原偏移和末项速度继承标记。
    fn attach_first_effect(&mut self, offset: [i32; 2]) -> Result<()> {
        self.calls
            .push(json!(["attach", 1, offset[0], offset[1], 0, 0, 0, 0, 0, 1]));
        Ok(())
    }
    /// 明确提供缓存动画的结束状态，不以移除次数伪造结束。
    fn first_effect_finished(&self) -> bool {
        self.finished
    }
    /// 已移除的缓存仍可再次收到原移除调用。
    fn remove_effect(&mut self, animation: UpperSlashAnimation) -> Result<()> {
        self.calls.push(json!(["remove", format!("{animation:?}")]));
        Ok(())
    }
}
/// 导出实际字段及独立职业枚举对应的原标志，探针不参与游戏对象的状态存储。
fn snapshot(state: &UpperSlashState, attack: &AttackInfo, environment: &mut Environment) -> Value {
    json!({"effect_started":state.effect==UpperSlashEffectState::Started,"armor_released":state.armor==UpperSlashArmorState::Released,
        "damage_bits":attack.damage.to_bits(),"damage_bonus":attack.damage_bonus,"lift_up":attack.lift_up,"push_aside":attack.push_aside,
        "calls":std::mem::take(&mut environment.calls)})
}
/// 真实 SKL 构造技能，算术边界仅覆盖该实例的等级行，不给生产代码添加资源特判。
fn main() -> Result<()> {
    let archive = Archive::open("dnf-client/Script.pvf", &KeyMaterial::default())?;
    let document = SkillDocument::parse(&archive.read("skill/swordman/upperslash.skl")?)?;
    let data = SkillDataTables::from_document(&document, 0, 0)?;
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for case in cases {
        let mut skill = CNRDSkill::new(46, data.clone());
        skill.level = 1;
        skill.data.level_info = case.row.map(|value| vec![value]).to_vec();
        let mut environment = Environment::default();
        let mut attack = AttackInfo::default();
        let mut state =
            UpperSlashState::begin_pve(&skill, &mut attack, case.weapon_kind.try_into().ok(), &mut environment)?;
        let mut trace = vec![snapshot(&state, &attack, &mut environment)];
        for operation in case.operations {
            match operation {
                Operation::Update {
                    frame,
                    weapon_kind,
                    finished,
                } => {
                    environment.finished = finished;
                    state.update(frame, weapon_kind.try_into().ok(), &mut environment)?;
                }
                Operation::Leave => state.leave(&mut environment)?,
            }
            trace.push(snapshot(&state, &attack, &mut environment));
        }
        output.push(trace);
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
