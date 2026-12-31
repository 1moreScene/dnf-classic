//! 942C54 的物件状态接收。预检选中的原生处理函数直接接收同一个状态和参数。
use super::super::{PassiveObject, factory::Class};
use anyhow::Result;
use dnf_protocol::peer::SetStatePacket;

/// 大多数物件状态由本体接收，台风需回传地面效果，罗刹需要技能来源，受击走公共耐久入口。
pub(in crate::passive_object) enum StateReceiver {
    Native(fn(&mut PassiveObject, u8, &[i32], i32) -> Result<()>),
    Typhoon([i32; 3]),
    Rasa,
    Damage,
    Action,
}

impl PassiveObject {
    /// 9459A1 控制席的报文先验阶段与参数，地图等已定位的入口仍交给本体校验。
    /// 只有未认领的类型可以继续尝试通用动作。返回 None 时拒收，不改变物件的场景或计时。
    pub(in crate::passive_object) fn state_receiver(
        &self,
        p: &SetStatePacket,
        from_peer: bool,
    ) -> Option<StateReceiver> {
        use StateReceiver::*;
        let (state, args) = (p.state, p.arguments.as_slice());
        let select = |valid: bool, receiver| {
            (!from_peer || valid).then_some(if state == crate::passive_object::state::DAMAGE { Damage } else { receiver })
        };
        if let Some(valid) = self.accepts_g0_state(state, args) {
            return select(valid, Native(Self::g0_state));
        }
        if let Some(valid) = self.accepts_extruder_state(state, args) {
            return select(valid, Native(Self::extruder_state));
        }
        if let Some(valid) = self.accepts_priest_field_state(state, args) {
            return select(valid, Native(Self::priest_state));
        }
        if let Some(valid) = self.accepts_priest_magic_state(state, args) {
            return select(valid, Action);
        }
        if let Some(valid) = self.accepts_crusader_state(state, args) {
            return select(valid, Native(Self::crusader_state));
        }
        match &self.definition.class {
            Class::CNAncientTrigger(_) => return select(self.accepts_ancient_state(state, args), Action),
            Class::GSeries(_) => {
                let receiver = if self.g_actor() { Native(Self::g_state) } else { Action };
                return select(self.accepts_g_state(state, args), receiver);
            }
            Class::CNEmp(_) => return select(args.is_empty() && self.accepts_emp_state(state), Action),
            Class::CNDoubleGunhawk(_) => {
                return select(self.accepts_gunhawk_state(state, args), Native(Self::gunhawk_return));
            }
            Class::CNC4Remote(_) => {
                return select(self.accepts_c4_state(state, args), Native(Self::c4_state));
            }
            Class::CNBlackRoseManager(_) => {
                return select(self.accepts_black_rose(state, args), Native(Self::black_rose_state));
            }
            _ => {}
        }
        if self.mage_chaser.is_some() {
            return select(self.accepts_chaser_state(state, args), Native(Self::chaser_state));
        }
        if state == crate::passive_object::state::DAMAGE {
            return select(args.len() == 7, Damage);
        }
        if self.mage_enhanced.is_some() {
            return select(self.accepts_enhanced_state(state, args), Native(Self::enhanced_state));
        }
        if self.additional.tempester.is_some() {
            // 由战斗实例先匹配空战机械的所属控制席和导弹，不在普通角色入口放宽授权。
            return select(false, Native(Self::air_missile_state));
        }
        // 6576DB、64F88D 的专用动作缺字段时在队友入口拒收，不能当成无参 ACT。
        // 4AA9E0 仍可写入通用状态，其他来源也保留原有动作校验。
        if let Some(valid) = self.accepts_typhoon_finish(state, args) {
            if valid {
                return Some(Typhoon(args.try_into().ok()?));
            }
            if from_peer {
                return None;
            }
        }
        if let Some(valid) = self.accepts_dragon_turn(state, args) {
            if valid {
                return Some(Native(|o, _, args, _| o.dragon_turn(args[0] as u8)));
            }
            if from_peer {
                return None;
            }
        }
        // 64EA63、64EAFC 只由飞行中的普通念气波发出带坐标的爆炸。
        // 队友入口按物件认领后校验，防止空参数回落到通用站立。地图仍按原动作入口处理。
        let burst = self.accepts_energy_burst(state, args);
        if burst || from_peer && matches!(self.definition.class, Class::CNEnergyBall(_)) {
            return select(burst, Native(|o, _, args, now| o.energy_burst(args.try_into()?, now)));
        }
        if self.rasa.is_some() && state == 2 {
            let valid = match args {
                [] => true,
                [id] => super::super::epidemic_rasa::status_columns(*id).is_some()
                    && self.rasa_binding().is_some(),
                _ => false,
            };
            return select(valid, Rasa);
        }
        select(args.is_empty(), Action)
    }
}
