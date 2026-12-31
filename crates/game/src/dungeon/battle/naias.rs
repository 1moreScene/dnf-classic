//! CNNaias 的 827450 读取当前目标，824350 在目标受击回调中按来源和朝向创建冰冻气体。
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::object::IsMyControlObject;
use super::*;
use crate::character::{equipment_effects::Restore, recovery::RecoveryVisual};
use crate::passive_object::EffectClip;
use crate::passive_object::{NativeChildCreation, ObjectDefinition, native_rtti};
use dnf_protocol::peer::StationaryObjectPacket;

pub(super) struct Parameters {
    wave: Arc<ObjectDefinition>,
    recovery: Option<Recovery>,
    gas: Option<(i32, Arc<ObjectDefinition>)>,
}

struct Recovery {
    interval: i32,
    percent: i32,
    clip: EffectClip,
}

/// 8242FC 和 824303 分别清理请求标记和相对出生时钟。计时不能随 AttackMotion 重置。
#[derive(Default)]
pub(super) struct Clock {
    pending: bool,
    until: i32,
}

impl Parameters {
    /// 8242E0 取 MOB int 0。824410 在相同类内为召唤师版选择另一份 ATK。
    pub(super) fn load(pvf: &Archive, id: u16, mob: &Doc) -> Result<Option<Box<Self>>> {
        if !native_rtti::naias(id.into()) {
            return Ok(None);
        }
        let wave = if id == 60006 { 30380 } else { 30094 };
        let gas = if native_rtti::naias_counter(id.into()) {
            let rate = mob.field("[int data]")?.integer(0)?;
            Some((rate, Arc::new(ObjectDefinition::load(pvf, 48023)?)))
        } else {
            None
        };
        let recovery = if id == 60006 {
            let values = mob.field("[int data]")?;
            Some(Recovery {
                interval: values.integer(3)?,
                percent: values.integer(4)?,
                clip: RecoveryVisual::clip(pvf, true)?,
            })
        } else {
            None
        };
        Ok(Some(Box::new(Self {
            recovery,
            wave: Arc::new(ObjectDefinition::load(pvf, wave)?),
            gas,
        })))
    }
}

impl Monster {
    /// 82A4A0 在进入普通 50B660 之前独立检查，严格超过截止值才请求原槽 3。
    pub(super) fn request_naias_recovery(&mut self, now: i32) -> Result<bool> {
        if self
            .data
            .naias
            .as_ref()
            .is_none_or(|p| p.recovery.is_none())
            || self.naias_clock.pending
            || now.wrapping_sub(self.created) <= self.naias_clock.until
            || !matches!(self.state, State::Waiting | State::Moving)
        {
            return Ok(false);
        }
        let Some(i) = self.data.attack_slot(3) else {
            return Ok(false);
        };
        self.switch(State::Attack(i), now)?;
        self.naias_clock.pending = true;
        Ok(true)
    }

    /// 8274C4…82766D 在下一次对象更新消费请求。无受体或已满血也必须重启计时。
    fn deliver_naias_recovery(&mut self, player: &mut PlayerCharacter, now: i32) -> Result<()> {
        if !self.naias_clock.pending
            || !matches!(self.state,State::Attack(i) if self.data.skills[i].index==3)
        {
            return Ok(());
        }
        let Some(heal) = self.data.naias.as_ref().and_then(|p| p.recovery.as_ref()) else {
            return Ok(());
        };
        self.naias_clock.pending = false;
        self.naias_clock.until = now.wrapping_sub(self.created).wrapping_add(heal.interval);
        // 82755C…827599 只接受 111h 友方角色。4BE060 只让受体控制端写 HP。
        let r = &mut player.runtime;
        if !IsMyControlObject(r) || r.hp.dead || self.attacks_team(r.combat_team(), 0x111) {
            return Ok(());
        }
        let maximum = r.attributes.integer("[hp max]")?;
        let ratio = heal.percent as f32 * 0.01_f32;
        let amount = crate::numeric::truncate_i32(f64::from(maximum) * f64::from(ratio))
            .min(maximum.saturating_sub(r.hp.value));
        if amount > 0 {
            // 82763E…82764D 传 1000、0、1。5AEC96 跳过场景倍率，5AEB64 选普通恢复动画。
            r.damage
                .delayed
                .push(Restore::new(true, false, amount, 0, 1000, now));
            player
                .effects
                .recovery
                .push(RecoveryVisual::from_clip(&heal.clip, true, r.height, now)?);
        }
        Ok(())
    }

    /// 82B270 按进入时的原始攻击槽选取 82A5F0 登记的准备音，动作实例已重置发射次数。
    pub(super) fn enter_naias(&mut self) {
        if self.data.naias.is_none() {
            return;
        }
        if let State::Attack(i) = self.state {
            let sound = match self.data.skills[i].index {
                0 => "WATERSOUL_ATK_1_READY",
                1 => "WATERSOUL_ATK_2_READY",
                _ => return,
            };
            self.native.sound_groups.push((-1, Some(sound)));
        }
    }

    /// 827450→824410 仅当目标存在且本机控制才消耗一次创建。跳帧仍用当前目标的 XY。
    pub(super) fn advance_naias(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        if self.data.naias.is_none() {
            return Ok(());
        }
        self.start_spirit_audio("WATERSOUL_01_LOOP", "WATERSOUL_CREATE");
        if party.controller {
            self.deliver_naias_recovery(player, now)?;
        }
        if !party.controller
            || self.attack_motion.emitted != 0
            || !matches!(self.state,State::Attack(i) if self.data.skills[i].index==1)
            || !GetAnimationFrameIndex(&self.animation).is_some_and(|frame| frame > 0)
        {
            return Ok(());
        }
        let Some(target) = self
            .control
            .target
            .and_then(|key| self.vapor.scene.iter().find(|c| c.key == key))
        else {
            return Ok(());
        };
        let [x, y, _] = target.position;
        let wave = self.data.naias.as_ref().unwrap().wave.clone();
        self.native_stationary(
            player,
            party,
            now,
            self.identity(),
            wave,
            [x, y, 0],
            self.right.into(),
            1,
            false,
        )?;
        self.attack_motion.emitted = 1;
        Ok(())
    }

    /// 824350 只为活动攻击者抽样，先抽样再检查控制权和同向。原回调没有 STUCK 过滤。
    pub(super) fn naias_counter(
        &mut self,
        right: bool,
        controller: bool,
        draw: impl FnOnce() -> u32,
    ) {
        let Some(params) = &self.data.naias else {
            return;
        };
        // 824B77 同样进入 824350。43E66E 对缺项返回零，仍须保留 82436D 的随机抽样。
        let roll = (draw() % 100) as i32;
        let Some((rate, def)) = params.gas.as_ref() else {
            return;
        };
        if roll >= *rate || !controller || right != self.right {
            return;
        }
        let mut position = self.position();
        position[2] += self.hit_height() / 2;
        self.objects.native_children.push(NativeChildCreation {
            source: self.identity(),
            definition: def.clone(),
            level: 10,
            position,
            right: self.right,
        });
    }
}

impl Battle {
    /// 15h 中 48023 亦可来自装备，先按所有者区分。接收端不重抽概率或用本机目标重定向。
    pub fn receive_naias(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        if !matches!(p.index, 30094 | 30380 | 48023) {
            return Ok(None);
        }
        let Some(i) = self
            .monsters
            .iter()
            .position(|m| Some(m.identity()) == p.owner && m.data.naias.is_some())
        else {
            return Ok(None);
        };
        let m = &self.monsters[i];
        if !self.accepts_stationary(sender, p)
            || m.master() != Some(sender)
            || m.acknowledged
            || p.direction != m.right.into()
        {
            return Ok(Some(false));
        }
        let params = m.data.naias.as_ref().unwrap();
        let wave = p.index != 48023;
        let def = if wave {
            if u32::from(p.index) != params.wave.index
                || p.parameter != 1
                || p.position[2] != 0
                || m.attack_motion.emitted != 0
                || !matches!(m.state,State::Attack(k) if m.data.skills[k].index==1)
            {
                return Ok(Some(false));
            }
            params.wave.clone()
        } else {
            let Some((rate, def)) = &params.gas else {
                return Ok(Some(false));
            };
            let mut pos = m.position();
            pos[2] += m.hit_height() / 2;
            if *rate <= 0 || p.parameter != 10 || p.position.map(i32::from) != pos {
                return Ok(Some(false));
            }
            def.clone()
        };
        let m = &mut self.monsters[i];
        m.install_stationary(p, def, now)?;
        if wave {
            m.attack_motion.emitted = 1;
        }
        Ok(Some(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真实 16h 召唤的回放在 peer 测试。本处另外检查未装入治疗动作的普通版保持原波动行为。
    #[test]
    fn naias_recovery_table() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &Default::default(),
        )?;
        let paths = Doc::paths(&pvf)?;
        for id in [600, 60006] {
            let (_, doc) = Doc::load(&pvf, &paths, id)?;
            let data = Parameters::load(&pvf, id.try_into()?, &doc)?.unwrap();
            assert_eq!(
                data.recovery.as_ref().map(|r| (r.interval, r.percent)),
                (id == 60006).then_some((60000, 2))
            );
        }
        Ok(())
    }
}
