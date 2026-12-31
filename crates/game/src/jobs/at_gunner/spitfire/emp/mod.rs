//! 战争女神的 EMP 磁暴。准备和出手沿用 CNGunner 的普通施法，装配完成后由 OBJ 持有数据。
use crate::global::object::{GetDirection, GetState, IsMyControlObject, getGrowType, getJob};
use crate::global::skill::{GetAttackBonusRate, GetCastTime, GetIntData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use crate::{
    action::Key,
    character::{
        StateRequestQueue,
        action_entry::ActionEntryRequest,
        actions::CommonActionControl,
        casting::Casting,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::SkillUseOptions,
        state::{CastingPhase, CharacterState},
    },
    jobs::{basic, player::PlayerCharacter},
    passive_object::{ObjectDefinition, ObjectWorld},
    skill::CNRDSkill,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{PassiveObjectHeader, StationaryObjectPacket, passive_network};
use dnf_pvf::Archive;
use std::sync::Arc;

pub(in crate::jobs) const EMP: i32 = 98;
const BOMB: u16 = 22278;
type StormPacket = StationaryObjectPacket<23>;

pub(in crate::jobs) struct EmpStorm {
    bomb: Arc<ObjectDefinition>,
    /// 在观察席的出手瞬间记录期望的 15h，换装及网络延迟不重新计算已投出的弹。
    expected: Option<StormPacket>,
}

/// 7285D0…72864C，公共状态十的六号参数选择 ATGunner.chr 的第二对投掷动作。
fn arguments(s: &CNRDSkill, env: &mut PlayerSkillEnvironment) -> [i32; 8] {
    Casting::arguments(EMP, GetCastTime(s, env), GetIntData(s, 0, Some(env)), 1)
}

/// 728523…728662 仅站立、跑动匹配。与其他主动技能共用材料、耗蓝、耐久、冷却和指令优惠。
pub(in crate::jobs) fn process(
    control: &CommonActionControl,
    input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    if !basic::ground_skill_allowed(control)
        || control.state == CharacterState::NormalAttack
        || input.match_skill(EMP)?.is_none()
        || !input.use_skill(EMP, SkillUseOptions::STANDARD)?
    {
        return Ok(false);
    }
    let args = arguments(&input.skills.skills[&EMP], input.environment);
    Ok(AddSetStatePacketActiveObject(
        queue,
        CharacterState::Casting,
        args.into(),
        1,
        true,
    ))
}

/// 719A40…719BA1 的末参为 13，四列均走 4D9B00 对应的伤害类别。4FA927 把方向 4 换成实际朝向。
fn packet(r: &CharacterRuntime, env: &mut PlayerSkillEnvironment) -> StormPacket {
    let s = &r.skills.skills[&EMP];
    let mut data = [0u8; 23];
    for (column, bytes) in data[..16].chunks_exact_mut(4).enumerate() {
        bytes.copy_from_slice(
            &(GetAttackBonusRate(s, column as i32, Some(env)) as f32).to_le_bytes(),
        );
    }
    let mut read = |column| GetIntData(s, column, Some(env));
    data[16..18].copy_from_slice(&(read(6) as u16).to_le_bytes());
    data[18] = read(1) as u8;
    data[19..21].copy_from_slice(&(read(2) as u16).to_le_bytes());
    data[21..].copy_from_slice(&(read(7) as u16).to_le_bytes());
    let right = GetDirection(&r.resources) == MovementDirection::Right;
    let [x, y, z] = r.position();
    let height = read(4);
    let forward = read(5);
    let x = if right {
        x.wrapping_add(forward)
    } else {
        x.wrapping_sub(forward)
    };
    StormPacket {
        owner: r.network_identity,
        identity: [u16::MAX, 0],
        index: BOMB,
        parameter: 0,
        direction: right.into(),
        position: [x, y, z.wrapping_add(height)].map(|v| v as i16),
        data,
    }
}

impl EmpStorm {
    /// 装备和技能等级重算时复用模板。施法动作由公共弹药入口装入。
    pub(in crate::jobs) fn load(a: &Archive) -> Result<Self> {
        Ok(Self {
            bomb: ObjectDefinition::load(a, BOMB.into())?.into(),
            expected: None,
        })
    }
    /// 7199D2…719A3A 准备只播放语音，出手时仅控制席真正创建 22278。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: &ActionEntryRequest,
        env: &mut PlayerSkillEnvironment,
        world: &mut ObjectWorld,
    ) -> Result<bool> {
        if entry.state != CharacterState::Casting {
            return Ok(false);
        }
        let preparing = match entry.arguments.as_slice() {
            [0, 0, EMP, ..] => true,
            [1] if r
                .casting
                .is_some_and(|c| c.skill == EMP && c.item_style == 0) =>
            {
                false
            }
            _ => return Ok(false),
        };
        let s = GetSkill(&r.skills, EMP)
            .filter(|s| s.level > 0 && !r.hp.dead && getGrowType(&r.attributes) == 4 && getJob(env) == 5)
            .context("EMP Storm unavailable")?;
        if preparing {
            ensure!(
                matches!(
                    r.action.state,
                    CharacterState::Standing | CharacterState::Running
                ) && entry.arguments == arguments(s, env),
                "invalid EMP Storm preparation"
            );
        }
        let cast = Casting::enter_with_rate(r, entry.clone(), 4, 1)?;
        self.expected = None;
        if cast.phase == CastingPhase::Preparing {
            r.resources.play("FG_EMPSTORM");
        } else {
            let p = packet(r, env);
            if IsMyControlObject(r) {
                self.spawn(world, p, r.resources.now_ms, true)?;
            } else {
                self.expected = Some(p);
            }
        }
        Ok(true)
    }

    /// 4FA3A0 与 94500B 经同一个角色定点物件工厂装入附加区。直接子对象只由母体管理。
    fn spawn(
        &self,
        w: &mut ObjectWorld,
        p: StormPacket,
        now: i32,
        controlling: bool,
    ) -> Result<bool> {
        if !w.permits_creation(p.owner.map(Key::Character), BOMB.into()) {
            return Ok(false);
        }
        let head = StationaryObjectPacket {
            owner: p.owner,
            identity: p.identity,
            index: p.index,
            parameter: p.parameter,
            direction: p.direction,
            position: p.position,
            data: [],
        };
        let id =
            crate::global::projectile::SendCreatePassiveObjectPacketPos(w, self.bomb.clone(), head, p.data.to_vec(), now, controlling)?;
        w.start_emp_storm(id, now)?;
        Ok(true)
    }
    /// 被打断、离开施法和换房均撤回上一份未消费的创建资格。
    pub(in crate::jobs) fn clear(&mut self) {
        self.expected = None;
    }
}

impl PlayerCharacter {
    /// 944CEE 先区分角色与母体归属，验证实发席、未占用编号、出手快照及完整的 23 字节。
    pub fn receive_emp_storm(&mut self, body: &[u8], seat: u8, now: i32) -> Result<bool> {
        EmpStorm::receive(
            self.gunner_actions.emp_storm.as_mut(),
            &self.runtime,
            &mut self.objects,
            body,
            seat,
            now,
        )
    }
}

impl EmpStorm {
    /// 944CEE 子件按原母物件独立认领，只有母弹创建需要施放中且尚未消费的技能快照。
    fn receive(
        storm: Option<&mut Self>,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let h = PassiveObjectHeader::decode(body)?;
        if IsMyControlObject(r)
            || h.moving
            || h.secondary != [u16::MAX, 0]
            || h.identity[0] != passive_network(seat)
            || h.identity[1] == u16::MAX
            || h.owner.is_none()
            || h.owner == Some(h.identity)
            || world
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(h.identity))
        {
            return Ok(false);
        }
        if matches!(h.index, 22279..=22281) {
            return world.receive_emp_child(body, seat, now);
        }
        let Some(storm) = storm else {
            return Ok(false);
        };
        if h.index != BOMB
            || h.owner != r.network_identity
            || GetState(&r.action) != CharacterState::Casting
            || !r.casting.is_some_and(|c| {
                c.item_style == 0 && c.skill == EMP && c.phase == CastingPhase::Casting
            })
        {
            return Ok(false);
        }
        let Some(expected) = &storm.expected else {
            return Ok(false);
        };
        // 944F66…944FC0 从 15h 取得母弹位置，不能用观察席当前的 04h 角色位置重算。
        let packet = StormPacket::decode_body(body)?;
        if !packet.matches_creation(expected)
            || !storm.spawn(world, packet, now, false)?
        {
            return Ok(false);
        }
        storm.clear();
        Ok(true)
    }
}

#[cfg(test)]
#[path="skills_test.rs"]
mod tests;
#[path = "../c4/mod.rs"]
pub(in crate::jobs) mod c4;
