//! CNMistylime 的 872ED0 在共享 +314 伤害计算后按原有序元素集合处理吸收。
use super::*;

#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum Class {CNMistylime,CNAzuriness}

impl Class {
    /// 7C22C0 两种原工厂均经过 CNSuccubus 的 7BF970 父构造和 872C30 出生反馈。
    pub(super) fn load(index:u16)->Option<Self> {
        match index {1060=>Some(Self::CNMistylime),1061=>Some(Self::CNAzuriness),_=>None}
    }
}

/// 872ED0 依 STL 集合顺序逐项折半，遇水或光立即吸收此时的剩余伤害。
pub(super) fn elemental_damage(attack:&AttackInfo,mut damage:i32)->(i32,Option<i32>) {
    for element in &attack.elemental_properties {
        match element {
            1|3=>return (0,Some(damage)),
            2|4=>damage=(f64::from(damage)*0.5) as i32,
            _=>{},
        }
    }
    (damage,None)
}

impl Monster {
    /// 原 CNMistylime 工厂的 +314 覆盖只改变本次结果，治疗提交仍复用 507180 的公共 HP 入口。
    pub(super) fn mistylime_damage(&mut self,attack:&AttackInfo,damage:i32,commit:bool,now:i32)->Result<i32> {
        if self.data.succubus!=Some(Class::CNMistylime) {return Ok(damage)}
        let (damage,heal)=elemental_damage(attack,damage);
        if commit && let Some(heal)=heal {self.assign_act_hp(self.hp.wrapping_add(heal),now)?;}
        Ok(damage)
    }
}
