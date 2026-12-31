//! 608480 / D98ECC，CNNugolBall 的飞行、落地和爆炸使用同一个对象身份。
/// 608480 的飞行和落地爆炸。
pub(super) const NUGOL_FLYING: u8 = crate::passive_object::state::FIRST_CUSTOM;
pub(super) const NUGOL_BURST: u8 = 3;

use crate::global::object::GetZPos;
use super::*;

pub(super) struct Resources {
    layers: [AttachedClip; 3],
    explosion: AttackInfo,
    pub(super) trail: Arc<crate::particle_scene::GraphicSource>,
}
impl Resources {
    /// 6CC6C0、6CC477 按 ETC 原槽取后层、爆炸主体和前层，攻击只读第一份 ETC ATK。
    pub(super) fn load(pvf: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Self> {
        let name = d.attacks.first().context("missing CNNugolBall ATK")?;
        let explosion = ResourceCheck::default()
            .attack(pvf, &relative(owner, name)?)?
            .context("missing explosion")?;
        let layer = |i: usize, n| {
            AttachedClip::load(
                pvf,
                owner,
                d.motions.get(i).context("missing CNNugolBall ANI")?,
                0,
                n,
            )
        };
        Ok(Self {
            layers: [layer(0, -100)?, layer(1, 0)?, layer(2, 1)?],
            explosion,
            trail: crate::global::particle::CreateParticleCreater(
                pvf,
                "passiveobject/monster/nugol/animation/bug-growl-ball1.ptl",
            )?,
        })
    }
}
impl PassiveObject {
    /// 6CC6EE 在状态二之前挂入负层。飞行阶段无基础 ATK。
    pub(super) fn start_nugol_ball(&mut self) -> Result<()> {
        if let factory::Class::CNNugolBall(r) = &self.definition.class {
            self.attached.push(r.layers[0].start(self.last, 0.)?);
            self.received_state = Some(NUGOL_FLYING);
        }
        Ok(())
    }
    /// 6CC260、6CC2CC、6CC644 共用一次 +2A0/+2A4，副本只等控制席的 05。
    pub(super) fn burst_nugol_ball(&mut self, now: i32) -> Result<()> {
        if self.received_state == Some(NUGOL_FLYING) && !self.remote {
            self.request_action(ActionTarget::Custom(1), now)?;
        }
        Ok(())
    }
    /// 6CC450 清除飞行运动、替换主体和命中表，爆炸不继承飞行时的目标。
    pub(super) fn nugol_ball_state(&mut self, state: u8, now: i32) -> Result<bool> {
        let definition = self.definition.clone();
        let factory::Class::CNNugolBall(r) = &definition.class else {
            return Ok(false);
        };
        ensure!(
            self.received_state == Some(NUGOL_FLYING) && state == NUGOL_BURST,
            "invalid CNNugolBall state"
        );
        self.received_state = Some(state);
        self.vehicle_emitter = None;
        self.homing = false;
        self.tracking = None;
        self.motion.velocity = [0.; 3];
        self.motion.position[2] = self.motion.position[2].max(0.);
        let body = &r.layers[1];
        self.install_motion(body.path.clone(), Some(body.clip.clone()), now)?;
        self.attached.push(r.layers[2].start(now, 0.)?);
        self.attack = Some(r.explosion.clone());
        self.attack_enabled = true;
        self.history.reset_for_attack();
        Ok(true)
    }
    /// 6CC686 检查新主体的结束标记，+170(0) 回收，不依赖父怪物是否存活。
    pub(super) fn advance_nugol_ball(&mut self, now: i32, finished: bool) -> Result<bool> {
        if !matches!(self.definition.class, factory::Class::CNNugolBall(_)) {
            return Ok(false);
        }
        match self.received_state {
            Some(NUGOL_FLYING) if GetZPos(self) <= 0 => self.burst_nugol_ball(now)?,
            Some(NUGOL_BURST) if finished => self.destroy()?,
            _ => {}
        }
        Ok(true)
    }
}

impl PassiveObject {
    /// 608560、6CC7A0。八种固定轨迹按 PTL 的两个角度选择针的 ANI，不镜像粒子的物理速度。
    pub(super) fn start_nugol_needle(&mut self) -> Result<()> {
        let factory::Class::CNNugolNeedle(motions) = &self.definition.class else {
            return Ok(());
        };
        let [a, b, _] = self
            .motion
            .spawn
            .rotation
            .map(|v| (v as i32).rem_euclid(360));
        let index = match (a, b) {
            (0, 0 | 180) => None,
            (45, 0) => Some(3),
            (45, 180) => Some(2),
            (90, _) => Some(1),
            (270, _) => Some(0),
            (315, 0) => Some(2),
            (315, 180) => Some(3),
            _ => return Ok(()),
        };
        if let Some(index) = index {
            let m = motions.get(index).context("CNNugolNeedle ETC")?;
            self.install_motion(m.path.clone(), Some(m.clip.clone()), self.last)?;
        }

        Ok(())
    }
}

impl PassiveObject {
    /// 6CC801、6CC82D、6CC85F 只修改对象朝向，不能翻转 PTL 的世界运动轴。
    pub fn animation_right(&self) -> bool {
        if matches!(self.definition.class, factory::Class::CNNugolNeedle(_)) {
            let [yaw, pitch, _] = self
                .motion
                .spawn
                .rotation
                .map(|v| (v as i32).rem_euclid(360));
            return !matches!((yaw, pitch), (0, 180) | (45, _));
        }
        self.motion.right
    }
}
