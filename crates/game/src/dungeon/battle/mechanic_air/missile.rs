//! 7D10D0 风暴发射。命中发生于被动对象 22225，喷焰只进入场景 ANI。
use crate::global::animation::{GetAnimationFrameIndex, SetAnimationCurrentTimeByFrame};
use super::*;
use crate::passive_object::EffectClip;

pub(super) struct Launcher {
    missile: Arc<ObjectDefinition>,
    jets: [EffectClip; 2],
    pub(super) flash: EffectClip,
    pub(super) timer: IntervalTimer,
    pub(super) received: i32,
    pub(super) salvo: super::at_mechanic::Salvo,
}

impl Launcher {
    /// 7D0DB0、7D10D0 两套枪口效果不具备单独的攻击能力。
    pub(super) fn load(pvf: &Archive, skill: Tempester) -> Result<Self> {
        Ok(Self {
            missile: Arc::new(ObjectDefinition::load(pvf, 22225)?),
            jets: [
                EffectClip::load(pvf, "monster/gunner/robot/tempesterani/effectmissile1.ani")?,
                EffectClip::load(pvf, "monster/gunner/robot/tempesterani/effectmissile2.ani")?,
            ],
            // 7D0EB1 按机体的 +3008 选择 E630E8 或 E630A8。
            flash: EffectClip::load(pvf, if skill.template == 60041 {
                "monster/gunner/robot/tempesteratani/effectgunshoot.ani"
            } else {
                "monster/gunner/robot/tempesterani/effectgunshoot.ani"
            })?,
            timer: IntervalTimer::new(skill.missile_timer[0], skill.missile_timer[1], false, true),
            received: 0,
            salvo: Default::default(),
        })
    }

    /// 7D1103 至 7D1153 两组枪口按机身和本次计数奇偶选择，7D13B8 写本枚拐点阈值。
    fn muzzle(skill: Tempester, [x, y, z]: [i32; 3], right: bool, index: i32) -> ([i32; 3], u16) {
        let odd = index & 1;
        let (dx, dz) = match (skill.template, odd) {
            (60041, 0) => (-22, 57),
            (60041, _) => (25, 60),
            (_, 0) => (-15, 63),
            _ => (15, 68),
        };
        (
            [x + if right { dx } else { -dx }, y, z + dz],
            if odd == 0 { 300 } else { 50 },
        )
    }
    /// 7D124F 取选中敌人的四分之一身高，无目标时沿机身方向前推二百并指定地面。
    pub(super) fn launch(
        &mut self,
        m: &mut Monster,
        p: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
        skill: Tempester,
        target: Option<([i32; 3], i32)>,
    ) -> Result<()> {
        if GetAnimationFrameIndex(&m.animation) == Some(4) && self.timer.isOnEvent(now) {
            let (position, span) =
                Self::muzzle(skill, m.position(), m.right, self.timer.count() - 1);
            m.native.sounds.push("TEMPESTER_MISSILE");
            for jet in &self.jets {
                jet.emit(&mut p.particles, position, m.right, None, now)?;
            }
            if party.controller {
                let [x, y, _] = m.position();
                let center = target.map_or(m.position(), |(p,_)| p);
                let target = self.salvo.select(m, center, skill.radius);
                let [tx, ty, tz] = target.map_or(
                    [x + if m.right { 200 } else { -200 }, y, 0],
                    |([a, b, c], h)| [a, b, c + h / 4],
                );
                let mut data = [0u8; 8];
                for (out, w) in data
                    .chunks_exact_mut(2)
                    .zip([tx as u16, ty as u16, tz as u16, span])
                {
                    out.copy_from_slice(&w.to_le_bytes());
                }
                let (_, id) = m.bind_stationary(
                    p,
                    party.summons,
                    party.seat,
                    now,
                    self.missile.clone(),
                    position,
                    m.right.into(),
                    skill.missile,
                )?;
                m.objects
                    .instances
                    .last_mut()
                    .unwrap()
                    .install_air_missile(&data, skill.template == 60041, now)?;
                if !party.others.is_empty() {
                    party.summons.created.push(
                        StationaryObjectPacket {
                            owner: Some(m.identity()),
                            identity: id,
                            index: 22225,
                            direction: m.right.into(),
                            position: position.map(|v| v as i16),
                            parameter: skill.missile,
                            data,
                        }
                        .message(),
                    );
                }
            }
            if self.timer.count() == self.timer.getEventMaxCount() {
                SetAnimationCurrentTimeByFrame(&mut m.animation, 5, now)?;
            }
        }
        Ok(())
    }
}

impl Battle {
    /// 944F0D 以发送席、直接来源、枪口顺序、阈值和本次技能伤害核对 22225，观察席不重新选敌。
    pub fn receive_tempester_missile(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<8>,
        now: i32,
    ) -> Result<bool> {
        if p.index != 22225 || !self.accepts_stationary(sender, p) {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && !m.acknowledged
                && m.hp > 0
                && !m.air_detonated()
        }) else {
            return Ok(false);
        };
        let Some(Body::Tempester {
            skill, launcher, ..
        }) = m.air_machine.as_deref().map(|a| &a.body)
        else {
            return Ok(false);
        };
        // 944F66 的发射点来自 15h，按本轮左右发射顺序反推机体高度。04 的水平插值不能否决本枚导弹。
        let ([_, _, dz], span) = Launcher::muzzle(*skill, [0; 3], m.right, launcher.received);
        if p.parameter != skill.missile
            || p.direction != m.right.into()
            || launcher.received >= skill.missile_timer[1]
            || !m.air_motion_height((i32::from(p.position[2]) - dz) as f32)
            || p.data[6..] != span.to_le_bytes()
        {
            return Ok(false);
        }
        let female = skill.template == 60041;
        m.install_stationary(p, launcher.missile.clone(), now)?;
        m.objects
            .instances
            .last_mut()
            .unwrap()
            .install_air_missile(&p.data, female, now)?;
        if let Body::Tempester { launcher, .. } = &mut m.air_machine.as_mut().unwrap().body {
            launcher.received += 1;
        }
        Ok(true)
    }
}
