//! 原 4BCF50→579990→4DAB10 的防御响应；与伤害数值中的防御率分开。
use anyhow::Result;
use serde::{Deserialize, Serialize};

/// 原响应码只在原数据边界转换；防御百分比由同一条有序附加效果链修改。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct DefenseResponse {
    pub kind: i32,
    pub damage_percent: i32,
}

impl DefenseResponse {
    /// 4BE4D2 响应二阻止当前接触产生对应的受击反应，伤害百分比仍独立交付。
    pub(crate) fn permits_contact_reaction(self) -> bool {
        self.kind != 2
    }


    /// 6FD500、77D060 的单次格挡只能降低剩余伤害，不能覆盖类型三。
    pub(crate) fn with_guard(mut self, percent: i32) -> Self {
        if self.kind != 3 {
            self.kind = 2;
            self.damage_percent = self.damage_percent.min(percent);
        }
        self
    }
    /// 69FDC0 查实际攻击者 +1C4（43E3D0），物件即使有角色归属也不继承角色类型位。
    pub(crate) fn with_ice_wall(self, protected:bool, active_source:bool)->Self {
        if protected && !active_source && self.kind!=3 { Self{kind:2,damage_percent:0} }else{self}
    }
    /// 4BE4D2…4BE505 只修改本击的反应类别，不改主体帧、持续覆盖和伤害比例。
    pub(crate) fn reaction_type(self, mut damage_type: i16, ignore_super_armor: i32) -> i16 {
        if damage_type != 2 && matches!(self.kind, 1 | 2) {
            damage_type = 1;
        }
        if damage_type == 1 && ignore_super_armor != 0 {
            return 0;
        }
        damage_type
    }
}

pub trait DefenseAppendage {
    /// 原 579990 先排除空指针再读取附加效果活动位。
    fn active(&self) -> bool;
    /// 原附加效果 +2C，后续效果必须见到前一效果修改后的百分比。
    fn receive_defense(&mut self, attacker: u32, percent: &mut i32) -> Result<i32>;
}

/// 原 +211C 门优先返回三；角色霸体只覆盖非三的响应，不跳过附加效果。
pub fn defense_response(
    protected: bool,
    super_armor: bool,
    attacker: u32,
    appendages: &mut [Option<Box<dyn DefenseAppendage>>],
) -> Result<DefenseResponse> {
    if protected {
        return Ok(DefenseResponse {
            kind: 3,
            damage_percent: 0,
        });
    }
    let mut response = DefenseResponse {
        kind: 0,
        damage_percent: 100,
    };
    for appendage in appendages.iter_mut().flatten() {
        if appendage.active() {
            response.kind = response
                .kind
                .max(appendage.receive_defense(attacker, &mut response.damage_percent)?);
        }
    }
    if response.kind != 3 && super_armor {
        response.kind = 1;
    }
    Ok(response)
}

/// 原角色公共防御状态及真正的活动效果对象，空槽不产生伪造的效果修正。
#[derive(Default)]
pub struct CharacterDefense {
    pub protected: bool,
    pub super_armor: bool,
    pub appendages: Vec<Option<Box<dyn DefenseAppendage>>>,
}
impl CharacterDefense {
    /// 资格、命中反馈与实际计算共用一个查询入口。
    pub fn query(&mut self, attacker: u32) -> Result<DefenseResponse> {
        self.query_with_protection(attacker, false)
    }
    /// 4BCF50 先检查 +211C，保护中不调用附加对象的百分比回调。
    pub(crate) fn query_with_protection(&mut self, attacker: u32, protected: bool) -> Result<DefenseResponse> {
        defense_response(
            self.protected || protected,
            self.super_armor,
            attacker,
            &mut self.appendages,
        )
    }
}
