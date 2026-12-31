//! CNGrabLegOfLotus 的受体、两层动画、收回及重复命中。每根触手单独计数。
use crate::global::animation::{AnimationSetPause, IsEnd};
use crate::global::attack::IsGrabable;
use crate::global::object::{GetDirection, GetState, GetZPos};
use super::*;
use crate::character::grab::Suspension;
use crate::jobs::player::PlayerCharacter;

pub(super) struct Leg {
    release: AttachedClip,
    over: AttachedClip,
    under: AttachedClip,
    attack: AttackInfo,
    count: i32,
}

pub(super) struct Binding {
    target: Identity,
    height: i32,
    hold: Suspension,
    remaining: i32,
    contractions: i32,
    shake: crate::character::grab::HoldShake,
    ready: bool,
}

impl Leg {
    /// 6C9CE0 读取首个整数，6C9D70、6CA230 分别选用动作一和零，附层取动作二。
    pub(super) fn load(pvf: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Self> {
        let [release, over, under, ..] = d.motions.as_slice() else {
            anyhow::bail!("incomplete GrabLegOfLotus")
        };
        let name = d.attacks.first().context("missing Grab.atk")?;
        let attack = ResourceCheck::default()
            .attack(pvf, &relative(owner, name)?)?
            .context("missing Grab ATK")?;
        Ok(Self {
            release: AttachedClip::load(pvf, owner, release, 0, 0)?,
            over: AttachedClip::load(pvf, owner, over, 0, 0)?,
            under: AttachedClip::load(pvf, owner, under, 0, -100)?,
            attack,
            count: *d.int_data.first().context("missing Grab repeat count")?,
        })
    }
}

impl PassiveObject {
    /// 6C9F90 只接受角色域、尚未被抓且通过 +30C 校验的目标。首次接触时保存释放原点。
    pub(crate) fn grab_leg_contact(
        &mut self,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let definition = self.definition.clone();
        let factory::Class::GrabLegOfLotus(leg) = &definition.class else {
            return Ok(());
        };
        let Some(target) = player.runtime.network_identity else {
            return Ok(());
        };
        if self.leg.is_some()
            || !self.attack_enabled
            || GetState(&player.runtime.action) == crate::character::state::CharacterState::Down
            || !IsGrabable(player, self.id)?
        {
            return Ok(());
        }
        let origin = player.runtime.position();
        let height = player.runtime.height;
        self.attack_enabled = false;
        // 6C9FEC 读取 TRAP_OCTOPUS_CATCH，原 SoundPacks 缺少 toctopus_catch.wav。
        self.install_motion(leg.over.path.clone(), Some(leg.over.clip.clone()), now)?;
        let mut lower = leg.under.start(now, 0.)?;
        lower.offset = [0, -2];
        AnimationSetPause(&mut lower.clock, true, now)?;
        self.attached.push(lower);
        self.animation
            .as_mut()
            .context("missing GrabLoopOver")?
            .SetPause(true, now)?;
        let z = GetZPos(self);
        self.motion.velocity[2] = if z > 150 {
            -750.
        } else {
            crate::physics::BASE_GRAVITY.abs() as f32 * 0.5
        };
        self.leg = Some(Box::new(Binding {
            target,
            height,
            remaining: leg.count,
            contractions: 0,
            shake: crate::character::grab::HoldShake::new(&player.runtime),
            ready: false,
            hold: Suspension {
                origin,
                position: origin,
                facing: GetDirection(&player.runtime.resources),
                impulse: Some([200, 200]),
                shakeable: true,
                protect_target: false,
                attached_at: None,
            },
        }));
        self.advance_leg(now)
    }

    /// 6CA070、6CA230 从拘束状态注销，安装松开动作，之后由控制端判断是否回到起始高度。
    fn release_leg(&mut self, leg: &Leg, now: i32) -> Result<()> {
        self.leg = None;
        self.attached.clear();
        self.attack_enabled = false;
        self.attack = None;
        self.motion.velocity[2] = crate::physics::BASE_GRAVITY.abs() as f32 * 0.5;
        self.install_motion(
            leg.release.path.clone(),
            Some(leg.release.clip.clone()),
            now,
        )
    }

    /// 6CA44D 越过 150 后将物件定位并恢复两只时钟。6C9C30 让角色中心跟随触手。
    pub(super) fn advance_leg(&mut self, now: i32) -> Result<()> {
        let definition = self.definition.clone();
        let factory::Class::GrabLegOfLotus(leg) = &definition.class else {
            return Ok(());
        };
        let [x, y, mut z] = self.position();
        let Some(b) = &mut self.leg else {
            if self.motion.velocity[2] <= 0. && z <= 40 {
                self.release_leg(leg, now)?
            } else if z > self.origin_height && (!self.remote || self.peer_id.is_none()) {
                self.destroy()?
            }
            return Ok(());
        };
        if !b.ready
            && ((self.motion.velocity[2] > 0. && z >= 150)
                || (self.motion.velocity[2] < 0. && z <= 150))
        {
            z = 150;
            self.motion.position[2] = z as f32;
            self.motion.velocity[2] = 0.;
            b.ready = true;
            self.animation
                .as_mut()
                .context("missing GrabLoopOver")?
                .SetPause(false, now)?;
            for layer in &mut self.attached {
                AnimationSetPause(&mut layer.clock, false, now)?;
            }
        }
        if b.ready {
            b.hold.position = [x, y - 1, (z - b.height / 2).max(0)];
        }
        Ok(())
    }

    /// 6CA2E9 由完成标志触发一次，6CA399 先累加次数再判断释放，不能复用接触框重复结算。
    pub(crate) fn leg_attack(
        &mut self,
        player: &PlayerCharacter,
        map: &crate::world::CNRDMap,
        now: i32,
    ) -> Result<Option<(AttackInfo, i32)>> {
        let Some(b) = &mut self.leg else {
            return Ok(None);
        };
        let definition = self.definition.clone();
        let factory::Class::GrabLegOfLotus(leg) = &definition.class else {
            return Ok(None);
        };
        if Some(b.target) != player.runtime.network_identity {
            return Ok(None);
        }
        if player.runtime.hp.dead {
            self.release_leg(leg, now)?;
            return Ok(None);
        }
        // 946170 → 51CF50 → 6C9EC0 只响应关联角色。AD8720 按当前速度计算动画时长，
        // 每满一组就减少一次，至少保留最后一次收紧。每个实例独立消费 21h 序号。
        if let Some(clock) = &self.animation {
            self.motion.position[0] += b.shake.advance(&player.runtime, clock, map, &mut b.hold, &mut b.remaining) as f32;
        }
        if !b.ready || !self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
            return Ok(None);
        }
        // 6CA399 已完成次数与 +890 的总次数分开，挣脱减少的是总次数。
        b.contractions += 1;
        let count = b.contractions;
        if b.contractions >= b.remaining {
            self.release_leg(leg, now)?;
        } else {
            self.animation
                .as_mut()
                .context("missing GrabLoopOver")?
                .restart(now)?;
        }
        self.class_sound("TRAP_OCTOPUS_TIGHTEN");
        Ok(Some((leg.attack.clone(), count)))
    }

    /// 6CA5E0 经 +1A8 读取攻击属性。仅有受击姿态的无伤辅助碰撞不能松开触手。
    pub(crate) fn hit_grabbing_leg(&mut self, positive: bool, now: i32) -> Result<bool> {
        let d = self.definition.clone();
        let factory::Class::GrabLegOfLotus(leg) = &d.class else {
            return Ok(false);
        };
        if self.leg.is_some() && positive {
            self.release_leg(leg, now)?;
        }
        Ok(true)
    }

    /// 供接收席在实际被抓者上推进计数，不能把每席本地角色当作同一个受体。
    pub(crate) fn leg_target(&self) -> Option<Identity> {
        self.leg.as_ref().map(|b| b.target)
    }

    /// 只要对象还在场就以被抓者的双标识返回拘束，离场由公共状态九清理路径恢复。
    pub(crate) fn lotus_hold(&self, target: Identity) -> Option<Suspension> {
        self.leg
            .as_ref()
            .filter(|b| !self.dead && b.target == target)
            .map(|b| b.hold)
    }
}
