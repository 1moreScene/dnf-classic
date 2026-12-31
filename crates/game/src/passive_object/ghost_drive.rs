//! 640D80 的 CNGhostHardAttackCharge。主体、附层和攻击从同一个 OBJ 顺序取出。
use crate::global::attack::SetCurrentAttackBonusRate;
use super::*;
use crate::character::active_status::ActiveStatus;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub(crate) enum Spirit {
    #[default]
    Khazan = 25,
    Saya = 36,
    Bremen = 41,
}

impl Spirit {
    /// 640E1B、640F68、64100D 以一对动作和一套攻击为一组。
    pub(crate) fn slot(self) -> usize {
        match self {
            Self::Khazan => 0,
            Self::Saya => 1,
            Self::Bremen => 2,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Strike {
    pub spirit: Spirit,
    pub bonus: u16,
    pub values: [u16; 3],
}

impl Strike {
    /// 79494C..794B8B 连写五个小端字，接收端用本人的技能修正结果逐字比对。
    pub(crate) fn data(self) -> [u8; 10] {
        let [first, second, third] = self.values;
        let mut bytes = [0; 10];
        for (chunk, word) in
            bytes
                .chunks_exact_mut(2)
                .zip([self.spirit as u16, self.bonus, first, second, third])
        {
            chunk.copy_from_slice(&word.to_le_bytes());
        }
        bytes
    }
}

struct AnimationPair {
    body: AttachedClip,
    layer: AttachedClip,
    attack: AttackInfo,
}

pub(super) struct Resources([AnimationPair; 3]);

impl Resources {
    /// 按 20023 的动作表和攻击表装载，先检查两个异常状态槽，出手时只克隆选中组。
    pub(super) fn load(a: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        ensure!(
            d.motions.len() == 6 && d.attacks.len() == 3,
            "invalid ghost drive OBJ"
        );
        let pair = |spirit: Spirit, status: Option<ActiveStatus>| -> Result<AnimationPair> {
            let n = spirit.slot();
            let attack = ResourceCheck::default()
                .attack(a, &relative(owner, &d.attacks[n])?)?
                .context("missing ghost drive ATK")?;
            if let Some(status) = status {
                ensure!(
                    attack.active_status[0].status == status as i32,
                    "invalid ghost drive status"
                );
            }
            Ok(AnimationPair {
                body: AttachedClip::load(a, owner, &d.motions[n * 2], 0, 0)?,
                layer: AttachedClip::load(a, owner, &d.motions[n * 2 + 1], 0, 1)?,
                attack,
            })
        };
        Ok(Box::new(Self([
            pair(Spirit::Khazan, None)?,
            pair(Spirit::Saya, Some(ActiveStatus::Freeze))?,
            pair(Spirit::Bremen, Some(ActiveStatus::Sleep))?,
        ])))
    }
}

impl PassiveObject {
    /// 640E8F、640FE1、641086 直接写 +244，6410B8..641110 写概率、等级和时长。
    pub(crate) fn install_drive(&mut self, strike: Strike, now: i32) -> Result<()> {
        let factory::Class::CNGhostHardAttackCharge(resources) = &self.definition.class else {
            anyhow::bail!("invalid ghost drive class");
        };
        let pair = &resources.0[strike.spirit.slot()];
        let body = pair.body.clone();
        let layer = pair.layer.start(now, 0.)?;
        let mut attack = pair.attack.clone();
        SetCurrentAttackBonusRate(&mut attack, i32::from(strike.bonus));
        if strike.spirit != Spirit::Khazan {
            let [probability, level, duration] = strike.values;
            let status = &mut attack.active_status[0];
            status.probability = f32::from(probability);
            status.level = i32::from(level);
            status.duration = i32::from(duration);
        }
        self.install_motion(body.path, Some(body.clip), now)?;
        self.attached.push(layer);
        self.attack = Some(attack);
        Ok(())
    }
}
