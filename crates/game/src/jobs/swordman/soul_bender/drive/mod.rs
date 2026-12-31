//! 噬灵鬼斩的追击。鬼神记忆属于角色，追击和尘土固定在出手位置。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::swordman as skill_id;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use super::*;
use crate::passive_object::ghost_drive::{Spirit, Strike};

const OBJECT: u16 = 20023;

#[cfg(test)]
#[path = "../skills/drive_test.rs"]
mod tests;

#[derive(Default)]
pub(super) struct Drive {
    spirit: Spirit,
    dust: Option<EffectClip>,
    pending: Option<Strike>,
    waiting: Option<(Strike, StationaryObjectPacket<10>)>,
}

impl Techniques {
    /// 7947BF、794BAE 在学习时预读独立地面动画和三组追击资源。
    pub(super) fn load_drive(&mut self, a: &Archive) -> Result<()> {
        self.ghost.drive.dust = Some(EffectClip::load(
            a,
            "character/swordman/effect/animation/hardattackchargeafterdust.ani",
        )?);
        self.objects
            .insert(OBJECT, ObjectDefinition::load(a, OBJECT.into())?.into());
        Ok(())
    }

    /// 77F488 默认卡赞。79E4C1、79E54B、79E5D5 只在成功出手时改写 +37A2。
    pub(in super::super) fn remember_drive(&mut self, id: i32) {
        self.ghost.drive.spirit = match id {
            skill_id::KHAZAN => Spirit::Khazan,
            skill_id::SAYA => Spirit::Saya,
            skill_id::BREMEN => Spirit::Bremen,
            _ => return,
        };
    }

    /// 79494C 从技能 6 当前等级取值，保留 4F2E70 写入的低十六位。
    pub(super) fn begin_drive(
        &mut self,
        r: &mut CharacterRuntime,
        modifier: &mut SkillModifierChain,
    ) {
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let spirit = self.ghost.drive.spirit;
        let group = spirit.slot() as i32;
        let strike = Strike {
            spirit,
            bonus: v.percent(skill_id::HARD_ATTACK_CHARGE, 1 + group) as u16,
            values: [4, 5, 6].map(|column| v.level(skill_id::HARD_ATTACK_CHARGE, column + group * 3) as u16),
        };
        r.resources.play(match spirit {
            Spirit::Khazan => "GHOST_DRIVE_KHAZAN",
            Spirit::Saya => "GHOST_DRIVE_SAYA",
            Spirit::Bremen => "GHOST_DRIVE_BREMEN",
        });
        self.ghost.drive.pending = Some(strike);
        self.ghost.drive.waiting = None;
    }

    /// 卡赞在 640E94..640F56 由对象初始化直接附给本人，无需命中。
    fn install_drive(
        obj: &mut crate::passive_object::PassiveObject,
        strike: Strike,
        common: &mut CommonSkills,
        now: i32,
    ) -> Result<()> {
        obj.install_drive(strike, now)?;
        if strike.spirit == Spirit::Khazan {
            let [strength, intelligence, duration] = strike.values;
            // 640E94 每次新分配，640F4C 分类 0 不设上限。57A043 只排除同一个指针。
            common.append_projection(
                skill_id::HARD_ATTACK_CHARGE,
                now,
                duration.into(),
                vec![
                    crate::global::status::CreateChangeStatus(stat::STRENGTH, false, strength.into()),
                    crate::global::status::CreateChangeStatus(stat::INTELLIGENCE, false, intelligence.into()),
                ],
            ).register_skill(0);
        }
        Ok(())
    }

    /// 51F090 放置尘土，4FA8F0 按本人朝向及相对坐标创建追击，只有控制端分配对象。
    pub(in super::super) fn emit_drive(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let drive = &mut self.ghost.drive;
        let Some(strike) = drive.pending else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        let [x, y, z] = r.position();
        let right = GetDirection(&r.resources) == Direction::Right;
        let mut dust = drive
            .dust
            .as_ref()
            .context("missing ghost drive dust")?
            .CreatePooledObject(now, [x, y, 0], right)?;
        dust.independent = true;
        let pos = [x, y + 1, z + 1];
        let mut packet = StationaryObjectPacket {
            owner: r.network_identity,
            identity: [0; 2],
            index: OBJECT,
            parameter: 0,
            position: pos.map(|n| n as i16),
            direction: if right {
                ObjectDirection::Right
            } else {
                ObjectDirection::Left
            },
            data: strike.data(),
        };
        if IsMyControlObject(r) {
            let id = world.create_at_level(
                self.objects[&OBJECT].clone(),
                pos.map(|n| n as f32),
                right,
                now,
                0,
            )?;
            let obj = world
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing ghost drive")?;
            Self::install_drive(obj, strike, &mut r.common_skills, now)?;
            if let Some(owner) = r.network_identity {
                packet.identity = obj.local_identity();
                obj.stationary_creation =
                    Some(Box::new(StationaryCreation::GhostDrive(packet, owner)));
            }
        } else {
            drive.waiting = Some((strike, packet));
        }
        drive.pending = None;
        world.effects.push(dust);
        Ok(())
    }

    /// 接收端采用第三阶段保存的技能数据与出手坐标，防止位移后重算落点或重放同一追击。
    pub(in super::super) fn receive_drive(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let drive = &mut self.ghost.drive;
        let (Some(owner), Some((strike, expected))) = (r.network_identity, drive.waiting.as_ref())
        else {
            return Ok(false);
        };
        let packet = StationaryObjectPacket::<10>::decode_with_secondary(body, owner)?;
        if IsMyControlObject(r)
            || !self.ghost.charging
            || self.ghost.phase != HARD_FOLLOW_UP
            || GetState(&r.action).job::<State>() != Some(State::HardAttack)
            || packet.owner != Some(owner)
            || packet.index != OBJECT
            || packet.parameter != expected.parameter
            || packet.position != expected.position
            || packet.direction != expected.direction
            || packet.data != expected.data
            || packet.identity[0] != passive_network(seat)
            || packet.identity[1] == u16::MAX
            || world
                .instances
                .iter()
                .any(|o| o.local_identity() == packet.identity)
        {
            return Ok(false);
        }
        let id = world.create_stationary(
            self.objects[&OBJECT].clone(),
            packet.position.map(i32::from),
            packet.direction.initial_right(),
            packet.parameter,
            now,
            (packet.identity[0], Some(packet.identity[1])),
        )?;
        let obj = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing ghost drive replica")?;
        Self::install_drive(obj, *strike, &mut r.common_skills, now)?;
        drive.waiting = None;
        Ok(true)
    }
}
