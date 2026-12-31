//! CNDecoy：68C590 的普通三轴、68C540 的随机暂停帧及68C620受体控制端的友方加速。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::{AnimationSetPause, SetAnimationCurrentTimeByFrame};
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetLevelData, GetSkill};
use crate::global::status::IsSetActiveStatus;
use super::*;
use crate::character::{active_status::{ActiveStatusSource,ActiveStatus},runtime::CharacterRuntime};
use crate::skill::SkillModifierChain;

pub(super) struct Decoy {slot:crate::attack::AttackActiveStatus,spirit_duration:i32,spirit_changes:Vec<dnf_pvf::equipment::ChangeStatus>}
impl Decoy {
    /// 68C620 与 68C830 以相同的 +880 查询 562690，越界的构造等级取零，仍保留吞食回收资格。
    fn from_skill(skill: &crate::skill::CNRDSkill, level: i32) -> Self {
        let read = |column| GetLevelData(skill, column, level, None);
        Self {
            slot: crate::attack::AttackActiveStatus {
                status: ActiveStatus::Haste as i32,
                probability: 100.,
                level: read(6),
                duration: read(7),
                parameters: vec![read(8), read(9)],
            },
            spirit_duration: read(1),
            spirit_changes: [(2, stat::MOVE_SPEED), (3, stat::ATTACK_SPEED), (4, stat::STRENGTH), (5, stat::INTELLIGENCE)]
                .into_iter()
                .map(|(column, kind)| crate::global::status::CreateChangeStatus(
                    kind,
                    false,
                    read(column) as f32,
                ))
                .collect(),
        }
    }
}
impl PassiveObject {
    /// 原构造只取0..2帧，暂停该ANI；普通Z速度200与加速度-800不伪造成PTL。
    pub(super) fn start_decoy(&mut self)->Result<()> {
        let factory::Class::Decoy(skill)=&self.definition.class else{return Ok(())};
        if !matches!(self.master,Some(Key::Character(_))) {
            self.decoy=Some(Decoy::from_skill(skill,self.level));
        }
        let draw =
            crate::random::next_time_random(None, &mut self.random, &mut || self.last as u32) % 3;
        if let Some(clock) = &mut self.animation {
            SetAnimationCurrentTimeByFrame(clock, draw as i32, self.last)?;
            AnimationSetPause(clock, true, self.last)?;
        }
        self.motion.velocity[2] = 200.;
        self.z_acceleration = Some(-800);
        self.enable_native_physics();
        // 68C590显式清+538；落地只停Z，不能走普通碰撞销毁。
        self.vanish_on_collision=false;
        self.success_sound=Some("PHASE_SHIFT".into());
        Ok(())
    }
    /// 5658E0(3,3)取原技能定义，等级来自对象构造参数；四列分别是Haste等级、时长及两个速度值。
    pub(super) fn install_decoy_parameters(
        &mut self,
        source: &CharacterRuntime,
        _modifier: &mut SkillModifierChain,
        data: &[u8],
    ) -> Result<()> {
        ensure!(data.is_empty(), "unexpected CNDecoy data");
        let skill = GetSkill(&source.skills, crate::jobs::constants::mage::WARP_ON_DAMAGE).context("missing Decoy skill definition")?;
        self.decoy = Some(Decoy::from_skill(skill, self.level));
        Ok(())
    }
    /// 68C830使用同一构造等级读取技能3列1至5，CNAdor吞食不会申请角色Haste。
    pub(crate) fn decoy_spirit_changes(&self)->Option<(i32,Vec<dnf_pvf::equipment::ChangeStatus>)> {
        let state=self.decoy.as_ref()?;Some((state.spirit_duration,state.spirit_changes.clone()))
    }
    /// +268两端都记录真实接触者，68C675明确以受体为this查询控制权，再申请Haste并+170(1)。
    pub(crate) fn consume_decoy(&mut self,target:&mut CharacterRuntime,world:&mut ObjectWorld,source:Option<&CharacterRuntime>)->Result<()> {
        let Some(state)=&self.decoy else{return Ok(())};
        let Some(id)=target.network_identity else{return Ok(())};
        if target.queue.object_flags&0x111!=0x111 || self.scene.iter().find(|c|c.network==Some(id))
            .and_then(|c|c.team).zip(self.candidate().team).is_none_or(|(a,b)|a!=b) {return Ok(())}
        let slot=state.slot.clone();self.allow_interception(Some(id));
        if !IsMyControlObject(target) || slot.level<=0 {return Ok(())}
        let status=source.map(ActiveStatusSource::character).transpose()?.unwrap_or_default();
        IsSetActiveStatus(target, &slot,status)?;
        world.intercept(self)
    }
    /// 与原+170(1)相同，只有真实13记录的受体能够替另一控制席位注销此类物件。
    pub(super) fn permits_forced_removal(&self)->bool {
        self.is_projectile() || matches!(self.definition.class,factory::Class::Decoy(_))
    }
}

#[cfg(test)]
#[path = "decoy/decoy_test.rs"]
mod tests;
