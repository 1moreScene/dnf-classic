//! 出拳时构造 15h 参数。登记后，由 ObjectWorld 独立推进 22228 的时钟、碰撞和销毁。
use super::{Delivery, OBJECT, Origin, PUNCH, Punch};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetPower};
use crate::{
    character::{movement::MovementDirection as Direction, runtime::CharacterRuntime},
    passive_object::ObjectWorld,
    skill::SkillModifierChain,
};
use anyhow::Result;
use dnf_protocol::peer::StationaryObjectPacket;

/// 71EDEA 按 S0…S2 的原序写入，673100 在独立对象中解码。
#[repr(i32)]
enum StaticColumn {
    Lift = 0,
    Push = 1,
    HitCount = 2,
}
const FIXED_DAMAGE: i32 = 0;

impl Punch {
    /// 71EDEA…71EEC8 在第四帧读取 S0、S1 两个 WORD 和 S2 一个 BYTE，4D9B00 读取固定列 0。
    pub(super) fn packet(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> StationaryObjectPacket<{ super::GAEBOLG_DATA_SIZE }> {
        let s = &r.skills.skills[&PUNCH];
        let [a, b] = (GetIntData(s, StaticColumn::Lift as i32, Some(m)) as u16).to_le_bytes();
        let [c, d] = (GetIntData(s, StaticColumn::Push as i32, Some(m)) as u16).to_le_bytes();
        let count = GetIntData(s, StaticColumn::HitCount as i32, Some(m)) as u8;
        let [x, y, z] = r.position();
        let right = GetDirection(&r.resources) == Direction::Right;
        StationaryObjectPacket {
            owner: r.network_identity,
            identity: [u16::MAX; 2],
            index: OBJECT,
            position: [x + if right { self.gate_x } else { -self.gate_x }, y - 1, z]
                .map(|p| p as i16),
            parameter: GetPower(s, FIXED_DAMAGE, Some(m)),
            direction: right.into(),
            data: [a, b, c, d, count],
        }
    }

    /// 4FA8F0…4FA3A0 同一登记流程建立本机实例和副本，只有本机提交 15h。
    pub(super) fn create(
        &self,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<{ super::GAEBOLG_DATA_SIZE }>,
        now: i32,
        origin: Origin,
    ) -> Result<()> {
        crate::global::projectile::SendCreatePassiveObjectPacketPos(
            w,
            self.definition.clone(),
            p.header(),
            p.data.to_vec(),
            now,
            matches!(origin, Origin::Controller),
        )?;
        Ok(())
    }

    /// 观察端只接受本次开关动作对应的物件。已由外层核对编号、席位及存活实例。
    pub(in crate::jobs::gunner::mechanic) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: &StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        if !Self::handles(GetState(&r.action)) {
            return Ok(false);
        }
        // 05、15 同批抵达时从当前技能取值，第四帧后沿用当时的参数。
        let mut expected = match &self.delivery {
            Delivery::Received => return Ok(false),
            Delivery::Waiting(packet) => packet.clone(),
            Delivery::Open => self.packet(r, modifier),
        };
        if IsMyControlObject(r)
            || r.hp.dead
            || p.owner.is_none()
            || p.owner != r.network_identity
            || !p.matches_creation(&expected)
        {
            return Ok(false);
        }
        // 944F66…944FC0 直接装入 15h 的三轴，05 的状态 34 没有提供观察端可复算的角色坐标。
        expected.identity = p.identity;
        expected.position = p.position;
        self.create(w, expected, now, Origin::Observer)?;
        self.delivery = Delivery::Received;
        Ok(true)
    }
}
