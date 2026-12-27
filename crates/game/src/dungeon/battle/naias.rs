//! CNNaias 的 827450 读取当前目标，824350 在目标受击回调中按来源和朝向创建冰冻气体。
use super::*;
use crate::passive_object::{ObjectDefinition, NativeChildCreation, native_rtti};
use dnf_protocol::peer::StationaryObjectPacket;

pub(super) struct Parameters {
    wave: Arc<ObjectDefinition>,
    gas: Option<(i32, Arc<ObjectDefinition>)>,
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
        Ok(Some(Box::new(Self {
            wave: Arc::new(ObjectDefinition::load(pvf, wave)?),
            gas,
        })))
    }
}

impl Monster {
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
        if !party.controller
            || self.attack_motion.emitted != 0
            || !matches!(self.state,State::Attack(i) if self.data.skills[i].index==1)
            || !self.animation.frame.is_some_and(|frame| frame > 0)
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
        let Some(params) = &self.data.naias else { return };
        // 824B77 同样进入 824350。43E66E 对缺项返回零，仍须保留 82436D 的随机抽样。
        let roll = (draw() % 100) as i32;
        let Some((rate, def)) = params.gas.as_ref() else { return };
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
