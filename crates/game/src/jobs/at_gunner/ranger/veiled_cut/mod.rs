//! 7010A0 隐匿切割。起手、钉刺射后跳与接收席共用同一个 CNVeiledCut 构造入口。
use crate::jobs::constants::gunner as skill_id;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetLevelData, GetSkill};
use crate::{
    action::Key,
    character::{movement::MovementDirection, runtime::CharacterRuntime, state::CharacterState},
    jobs::gunner::GunnerState,
    passive_object::{ObjectDefinition, ObjectSpawn, ObjectWorld, StationaryCreation},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result};
use dnf_protocol::peer::StationaryObjectPacket;
use dnf_pvf::Archive;
use std::sync::Arc;

pub(in crate::jobs) use crate::jobs::constants::at_gunner::VEILED_CUT as SKILL;

/// 70DB41、70D4FB、70EAAA、71CD70、712CC7、70DB80 的对象顺序。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cut {
    AerialKnee,
    Windmill,
    FastKnee,
    TreadShoot,
    AirRaid,
    AerialGatling,
}

impl Cut {
    /// 7010A0 的两个实参。伤害列和对象编号来自同一个调用点。
    fn arguments(self) -> (i32, u16) {
        match self {
            Self::AerialKnee => (4, 22263),
            Self::Windmill => (5, 22264),
            Self::FastKnee => (6, 22265),
            Self::TreadShoot => (7, 22266),
            Self::AirRaid => (8, 22267),
            Self::AerialGatling => (9, 22268),
        }
    }

    /// 7010D6…70126A 只在实际创建时读有效技能等级。出血攻击力使用普通等级列。
    fn data(self, r: &CharacterRuntime, m: &mut SkillModifierChain) -> Option<(i32, [u8; 14])> {
        let s = GetSkill(&r.skills, SKILL).filter(|s| s.level > 0)?;
        let mut level = |column| GetLevelData(s, column, s.level, Some(m));
        let mut bytes = [0; 14];
        let probability = (f64::from(level(0)) * f64::from(0.1_f32)) as f32;
        bytes[0..4].copy_from_slice(&probability.to_le_bytes());
        bytes[4..6].copy_from_slice(&(level(1) as u16).to_le_bytes());
        bytes[6..10].copy_from_slice(&level(2).to_le_bytes());
        bytes[10..14].copy_from_slice(&level(3).to_le_bytes());
        let bonus = GetAttackBonusRate(s, self.arguments().0, Some(m)).wrapping_sub(100);
        Some((bonus, bytes))
    }
}

pub(in crate::jobs) struct VeiledCut {
    definitions: Vec<Arc<ObjectDefinition>>,
    /// 70DDDB 在试探时写 +357C，试探失败或打断后不再允许后跳触发。
    tread: bool,
    /// 接收席的一次性创建许可。未持有控制权时不自行产生切割或出血。
    pending: Option<(Cut, CharacterState)>,
}

impl VeiledCut {
    /// 女枪装配技能 94 时由 LST 和六个 OBJ 分别取得 ANI 与 ATK。
    pub(in crate::jobs) fn load(a: &Archive) -> Result<Box<Self>> {
        use Cut::*;
        let definitions = [
            AerialKnee,
            Windmill,
            FastKnee,
            TreadShoot,
            AirRaid,
            AerialGatling,
        ]
        .into_iter()
        .map(|cut| ObjectDefinition::load(a, cut.arguments().1.into()).map(Arc::new))
        .collect::<Result<_>>()?;
        Ok(Box::new(Self {
            definitions,
            tread: false,
            pending: None,
        }))
    }

    /// 旧状态 0、11 不触发。20 的 BBQ 目标确认在 70D970 跳过创建，不能重复出手。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &CharacterRuntime,
        old: CharacterState,
        args: &[i32],
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        use GunnerState::*;
        let state = GetState(&r.action).job::<GunnerState>();
        let cancelled = !matches!(old, CharacterState::Standing | CharacterState::Running);
        self.pending = None;
        if state == Some(TreadShoot) && matches!(args, [crate::jobs::gunner::punisher::CAPTURE, _]) {
            if self.tread && !IsMyControlObject(r) {
                self.pending = Some((Cut::TreadShoot, GetState(&r.action)));
            }
            return Ok(());
        }
        self.tread = cancelled && state == Some(TryTread);
        if !cancelled {
            return Ok(());
        }
        let cut = match (state, args) {
            (Some(AerialKnee), [skill_id::AERIAL_KNEE]) => Cut::AerialKnee,
            (Some(AerialKnee), [skill_id::BBQ]) if old.job::<GunnerState>() != Some(AerialKnee) => {
                Cut::AerialGatling
            }
            (Some(Windmill), [skill_id::WINDMILL]) => Cut::Windmill,
            (Some(FastKnee), []) => Cut::FastKnee,
            (Some(AirRaid), _) => Cut::AirRaid,
            _ => return Ok(()),
        };
        if IsMyControlObject(r) {
            self.emit(cut, r, m, world)?;
        } else {
            self.pending = Some((cut, GetState(&r.action)));
        }
        Ok(())
    }

    /// 71CD62 在滑行切至后跳后才采样，控制端在 22207 之前发出 22266。
    pub(in crate::jobs) fn jump(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        if std::mem::take(&mut self.tread) && IsMyControlObject(r) {
            self.emit(Cut::TreadShoot, r, m, world)?;
        }
        Ok(())
    }

    /// 4FA8F0 将方向 4 换成施放者实际朝向，定点偏移全零。
    fn emit(
        &self,
        cut: Cut,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        let Some((bonus, data)) = cut.data(r, m) else {
            return Ok(());
        };
        let p = StationaryObjectPacket {
            identity: [u16::MAX; 2],
            owner: r.network_identity,
            index: cut.arguments().1,
            parameter: bonus,
            direction: (GetDirection(&r.resources) == MovementDirection::Right).into(),
            position: r.position().map(|v| v as i16),
            data,
        };
        self.create(cut, world, p, r.resources.now_ms, false)
    }

    /// 94500B 只消费对应动作的一次创建。两份归属已由定长解码和调用端分别检查。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        let Some((cut, state)) = self.pending else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || r.hp.dead
            || p.owner.is_none()
            || p.owner != r.network_identity
            || !p.direction.horizontal()
            || p.index != cut.arguments().1
            || N != 14
            || GetState(&r.action) != state
        {
            return Ok(false);
        }
        let Some((bonus, data)) = cut.data(r, m) else {
            return Ok(false);
        };
        if p.parameter != bonus || p.data.as_slice() != data {
            return Ok(false);
        }
        self.create(
            cut,
            world,
            StationaryObjectPacket {
                identity: p.identity,
                owner: p.owner,
                index: p.index,
                parameter: p.parameter,
                position: p.position,
                direction: p.direction,
                data,
            },
            now,
            true,
        )?;
        self.pending = None;
        Ok(true)
    }

    /// 603B00 与 603B60 共用定点对象、附加区和原有攻击历史，双方均由该实例持有实际判定框。
    fn create(
        &self,
        cut: Cut,
        world: &mut ObjectWorld,
        packet: StationaryObjectPacket<14>,
        now: i32,
        remote: bool,
    ) -> Result<()> {
        let [network, uid] = packet.identity;
        let id = world.stationary_with_binding(
            ObjectSpawn {
                definition: self.definitions[cut as usize].clone(),
                level: packet.parameter,
                master: packet.owner.map(Key::Character),
            },
            packet.position.map(i32::from),
            packet.direction.initial_right(),
            now,
            remote.then_some((network, Some(uid))),
        )?;
        let object = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing CNVeiledCut")?;
        if remote {
            object.receive_projectile(packet.identity);
        }
        object.apply_creation_data(&packet.data)?;
        if !remote && let Some(owner) = packet.owner {
            object.stationary_creation =
                Some(Box::new(StationaryCreation::VeiledCut(packet, owner)));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "veiled_cut_test.rs"]
mod tests;
