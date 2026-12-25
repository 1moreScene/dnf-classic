//! 608480 / D98ECC，CNNugolBall 的飞行、落地和爆炸使用同一个对象身份。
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
            trail: crate::particle_scene::GraphicSource::load(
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
            self.received_state = Some(2);
        }
        Ok(())
    }
    /// 6CC260、6CC2CC、6CC644 共用一次 +2A0/+2A4，副本只等控制席的 05。
    pub(super) fn burst_nugol_ball(&mut self, now: i32) -> Result<()> {
        if self.received_state == Some(2) && !self.remote {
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
            self.received_state == Some(2) && state == 3,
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
            Some(2) if self.position()[2] <= 0 => self.burst_nugol_ball(now)?,
            Some(3) if finished => self.destroy()?,
            _ => {}
        }
        Ok(true)
    }
}
