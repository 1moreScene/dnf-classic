//! 865920、860FC0、86B460 和 861F50 的选敌模式。拉比纳使用同版的场地落雪和预警实现。
use crate::global::animation::GetAnimationFrameIndex;
use super::*;
mod beast;
mod looger;
mod warriors;
use crate::passive_object::{EffectClip, breakable::choose_snow_targets};
use dnf_protocol::peer::{StationaryObjectPacket, WarningData};
pub(super) use warriors::Warrior;

/// 动作状态 21，映射使用 17 作为首个扩展状态。与 AI 模式编号分开。
const SHOUT: State = State::Custom(4);
// 8654E8 的 23 与 21 均使用喊话动作，两条分支的计时和台词不同。
const LOOGER_WARNING: State = State::Custom(6);

pub(super) struct Avalanche {
    balloons: [EffectClip; 2],
    count: usize,
    copies: i32,
    pub(super) punches: usize,
    voice: i32,
    speed: i16,
    duration: i32,
    chance: i32,
}

#[derive(Default)]
pub(super) struct Cast {
    start: i32,
    pending: bool,
    receiving: bool,
    received: usize,
}

impl Avalanche {
    /// 863FB5 切换附加动作零，863E26、863EE4 从根目录分别装入两个独立动画。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        mob: &Doc,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
        custom: &mut BTreeMap<usize, Motion>,
    ) -> Result<Option<Box<Self>>> {
        if id != 50079 {
            return Ok(None);
        }
        custom.insert(
            4,
            motion("[etc motion]", 0)?.context("missing Labina shout")?,
        );
        let row = mob.field("[int data]")?;
        Ok(Some(Box::new(Self {
            balloons: [
                EffectClip::load(pvf, "monster/bantu/labinaanimation/avalancheballoon.ani")?,
                EffectClip::load(pvf, "monster/bantu/labinaanimation/specialballoon.ani")?,
            ],
            copies: row.integer(4)?,
            punches: row.integer(12)?.try_into()?,
            voice: row.integer(11)?,
            speed: row.integer(5)?.try_into()?,
            duration: row.integer(6)?,
            chance: row.integer(7)?,
            count: row.integer(8)?.try_into()?,
        })))
    }

    /// 863138…86319A 的模式二使用相同平面坐标，只有实际雪块从 400 落下。
    pub(super) fn request(&self, x: i16, y: i16) -> WarningData {
        WarningData {
            index: 48049,
            level: self.copies,
            position: [x, y, 400],
            direction: 4,
            speed: self.speed,
        }
    }
}

/// 4FAA40 将预警的 Z 置零，方向四继承发起者，包内保留原始目标高度。
pub(super) fn falling_warning(
    owner: [u16; 2],
    identity: [u16; 2],
    data: WarningData,
    right: bool,
) -> StationaryObjectPacket<24> {
    let [x, y, _] = data.position;
    StationaryObjectPacket {
        owner: Some(owner),
        identity,
        index: 48012,
        parameter: 2,
        position: [x, y, 0],
        direction: right.into(),
        data: data.encode(),
    }
}

impl Monster {
    /// 861731 的反击概率仅在 CNEliteFighter 的派生链上存在。
    pub(super) fn elite_counter(&self) -> Option<i32> {
        self.data.attack_motion.bantu.as_ref()?.counter
    }

    /// 944751 → 861CE0 先检查直接攻击者的 +1C0。原函数随后尾调 8659F0，普通受击照常结算。
    pub(super) fn elite_contact(
        &mut self,
        attacker: crate::action::Key,
        controller: bool,
        now: i32,
        draw: impl FnOnce() -> u32,
    ) -> Result<()> {
        let Some(chance) = self.elite_counter() else {
            return Ok(());
        };
        if self.hp > 0
            && !self.warrior.as_ref().unwrap().counter_locked
            && self.state_packet().state != 14
            && ((draw() % 100) as i32) < chance
        {
            // 861D5D 直接写 +5D8 的目标，不发送 500840 的换敌通知。
            self.control.target = Some(attacker);
            self.warrior.as_mut().unwrap().counter_locked = true;
            if controller {
                self.start_native_slot(3, now)?;
            }
        }
        Ok(())
    }

    /// 50B180 先处理来源与公共模式。13 获取目标时才播发现声，14/15 只换模式。
    pub(super) fn ridge_mode(&mut self, now: i32, mut draw: impl FnMut() -> u32) -> Result<()> {
        let id = self.info.monster_index;
        if !matches!(
            id,
            1012 | 1013
                | 1014
                | 1016
                | 1017
                | 10000
                | 50079
                | 50085
                | 50086
                | 50088
                | 50089
                | 50503
                | 55009
                | 55010
                | 60111
        ) {
            return Ok(());
        }
        let target = self.control.target.is_some();
        self.advance_native_ai_mode_base(target, now)?;
        match self.native_ai_mode.mode {
            0 => {
                self.initialize_native_ai_mode(now)?;
                // 86C2E0 先跑冰虎 86B460，再读刚写回的 +22DC。此处只有初始模式
                // 能在同一次思考中继续转入追击。原先已在 13 的发现声由父类处理。
                if self.shavante.is_some() && target {
                    let announce = self.native_ai_mode.mode == 13;
                    self.change_native_ai_mode(4, now)?;
                    if announce {
                        self.request_speech(24, Some(1), false);
                    }
                }
            }
            4 | 5 if !target => self.change_native_ai_mode(13, now)?,
            13..=15 if target => {
                let discover = self.native_ai_mode.mode == 13;
                self.change_native_ai_mode(4, now)?;
                if discover {
                    // 861543…86155B 的 +3018 是整数槽二，普通战士和冰虎不抽签。
                    match id {
                        1013 | 55010 => {
                            if ((draw() % 100) as i32)
                                < self.data.amazones_voice.unwrap_or_default()
                            {
                                self.native.sounds.push("AMAZONES");
                            }
                        }
                        1016 | 1017 | 10000 | 50086 | 60111 => self.native.sounds.push("ICETIGER"),
                        1014 => self.request_speech(24, Some(5), false),
                        50079 => self.roll_avalanche(now, draw)?,
                        _ => self.native.sounds.push("R_BANTU"),
                    }
                }
            }
            4 if target && self.bones.is_some() => self.roll_beast(now, draw)?,
            4 if target => self.roll_avalanche(now, draw)?,
            _ => {}
        }
        Ok(())
    }

    /// 861FB0 和 862050 在原状态零按百分率抽取，行走与待机共享状态零。
    fn roll_avalanche(&mut self, now: i32, mut draw: impl FnMut() -> u32) -> Result<()> {
        if let Some(def) = &self.data.avalanche
            && matches!(self.state, State::Moving | State::Waiting)
            && ((draw() % 100) as i32) < def.chance
        {
            self.switch(SHOUT, now)?;
        }
        Ok(())
    }

    /// 863DDD 退出 21 到状态三不生成预警。521B70 让两个独立气泡继续跟随原点，换招不撤掉。
    pub(super) fn enter_ridge(&mut self, previous: State, now: i32) -> Result<()> {
        if self.warrior.is_some() {
            self.enter_warrior(previous);
        }
        if self.info.monster_index == 50089 {
            self.enter_emre(now)?;
        }
        if self.elite_counter().is_some()
            && matches!(self.state, State::Attack(i) if self.data.skills[i].index == 3)
        {
            self.request_speech(24, Some(3), false);
            self.native.sounds.push("BANTU_03");
        }
        if self.bones.is_some() {
            self.on_tiger_cast(previous, now);
            self.enter_beast(now)?;
            self.enter_looger(now)?;
        }
        if self.data.amazones_voice.is_some()
            && let State::Attack(i) = self.state
        {
            match self.data.skills[i].index {
                0 => self.native.sounds.push("STRONG_LOWKICK_SWING"),
                3 => self.request_speech(24, Some(0), false),
                _ => {}
            }
        }
        let Some(cast) = self.avalanche.as_mut() else {
            return Ok(());
        };
        if previous == SHOUT {
            cast.pending = !matches!(self.state, State::Knockback(_));
            if !cast.pending {
                cast.receiving = false;
            }
        }
        if self.state == SHOUT {
            cast.start = now;
            cast.received = 0;
            cast.receiving = true;
            self.walking_velocity = [0.; 2];
            let pos = self.position();
            for clip in &self.data.avalanche.as_ref().unwrap().balloons {
                self.objects
                    .effects
                    .push(clip.AddDrawOnlyAniFromParent(now, pos, [0; 3], self.right)?);
            }
            self.native.sounds.push("R_SNOW_SLIDE_VOICE");
        }
        Ok(())
    }

    /// 865FA0、866010 独立抽取两次，按当前生命严格低于上限乘原阈值播放。
    pub(super) fn ridge_voice(&mut self, player: &mut PlayerCharacter) {
        if !matches!(self.state, State::Waiting | State::Moving) || self.hp <= 0 {
            return;
        }
        let (chance, sounds) = if let Some(a) = &self.data.avalanche {
            (a.voice, ["R_LABINA_UP", "R_LABINA_DOWN"])
        } else if let Some(l) = &self.data.looger {
            (l.voice, ["R_LOOGER_UP", "R_LOOGER_DOWN"])
        } else {
            return;
        };
        for (sound, threshold) in sounds.into_iter().zip([0.8, 0.3]) {
            if ((player.runtime.damage.random_value() % 100) as i32) < chance
                && f64::from(self.max_hp()) * threshold > f64::from(self.hp)
            {
                self.native.sounds.push(sound);
            }
        }
    }

    /// 8626A4…862772 在时限内安装 CNSuperArmor。只有控制端严格超过槽六后才提交站立。
    pub(super) fn advance_avalanche(&mut self, controller: bool, now: i32) -> Result<()> {
        let Some(cast) = &self.avalanche else {
            return Ok(());
        };
        if self.state == SHOUT
            && controller
            && now.wrapping_sub(cast.start) > self.data.avalanche.as_ref().unwrap().duration
        {
            self.switch(State::Waiting, now)?;
        }
        Ok(())
    }

    /// 862FD0 按异队 11h 实例无放回抽取。863102 和 863120 依次按队伍人数与候选数截断。
    pub(super) fn resolve_avalanche(
        &mut self,
        controller: bool,
        members: usize,
        player: &PlayerCharacter,
    ) {
        let Some(cast) = self.avalanche.as_mut() else {
            return;
        };
        if !std::mem::take(&mut cast.pending) || !controller {
            return;
        }
        let def = self.data.avalanche.as_ref().unwrap();
        let positions = choose_snow_targets(
            &self.vapor.scene,
            Some(i32::from(self.team())),
            def.count.min(members),
            &mut player.runtime.damage.random.borrow_mut().seed,
        );
        for [x, y, _] in positions {
            self.native.lotus.push(def.request(x as i16, y as i16));
        }
    }

    /// 15 可早于退出 21 的 05 到达。按本轮上限、模板、参数、实际落点与团队席位核验。
    pub(super) fn receive_avalanche(
        &mut self,
        pvf: &Archive,
        p: &StationaryObjectPacket<24>,
        members: usize,
        now: i32,
    ) -> Result<bool> {
        let owner = self.identity();
        let Some(cast) = self.avalanche.as_mut() else {
            return Ok(false);
        };
        let def = self.data.avalanche.as_ref().unwrap();
        let data = def.request(p.position[0], p.position[1]);
        if !cast.receiving
            || cast.received >= def.count.min(members)
            || *p != falling_warning(owner, p.identity, data, p.direction.initial_right())
        {
            return Ok(false);
        }
        self.objects.monster_warning(pvf, owner, p, true, now)?;
        cast.received += 1;
        Ok(true)
    }

    /// 862706→4729C0；霸体在喊叫状态中生效，状态三退出时不再保留。
    pub(super) fn shouting(&self) -> bool {
        (self.avalanche.is_some() || self.bones.is_some()) && self.state == SHOUT
            || self.beast_cast()
    }
}

pub(super) struct Looger {
    bone: Arc<crate::passive_object::ObjectDefinition>,
    upper: EffectClip,
    start: EffectClip,
    balloons: [EffectClip; 3],
    amount: i32,
    voice: i32,
    cast_time: i32,
    warning_time: i32,
    aura: beast::Definition,
    summoning: [EffectClip; 2],
}

#[derive(Default)]
pub(super) struct Bones {
    call: looger::Call,
    buff: beast::Buff,
    origin: [i32; 3],
    right: bool,
    emitted: bool,
    launched: bool,
    received: u8,
}

impl Looger {
    /// 865674…865759 的两个气泡与独立骨头动画，862399 和 8623CB 共用整数槽九。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        mob: &Doc,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
        custom: &mut BTreeMap<usize, Motion>,
    ) -> Result<Option<Box<Self>>> {
        if id != 1014 {
            return Ok(None);
        }
        custom.insert(
            4,
            motion("[etc motion]", 0)?.context("missing Looger shout")?,
        );
        custom.insert(6, motion("[etc motion]", 0)?.context("missing Looger warning")?);
        Ok(Some(Box::new(Self {
            warning_time: mob.field("[int data]")?.integer(20)?,
            aura: beast::Definition::load(pvf, mob, motion, custom)?,
            cast_time: mob.field("[int data]")?.integer(4)?,
            summoning: [
                EffectClip::load(pvf, "monster/bantu/bmlanimation/summon/magic.ani")?,
                EffectClip::load(pvf, "monster/bantu/bmlanimation/summon/auraobject.ani")?,
            ],
            bone: Arc::new(crate::passive_object::ObjectDefinition::load(pvf, 30417)?),
            upper: EffectClip::load(pvf, "monster/bantu/bmlanimation/uppereffect/uppunch.ani")?,
            start: EffectClip::load(pvf, "monster/bantu/bmlanimation/bonethrow/skel-st.ani")?,
            balloons: [
                EffectClip::load(pvf, "monster/bantu/bmlanimation/specialballoon.ani")?,
                EffectClip::load(pvf, "monster/bantu/bmlanimation/boneballoon.ani")?,
                EffectClip::load(pvf, "monster/bantu/bmlanimation/chillingballoon.ani")?,
            ],
            amount: mob.field("[int data]")?.integer(9)?,
            voice: mob.field("[int data]")?.integer(22)?,
        })))
    }
}

impl Bones {
    /// 4FA968…4FA97F 只按朝向翻转 X。862391、8623C1 两发的横轴为七十一和七十四。
    fn position(&self, index: u8) -> [i32; 3] {
        let [x, y, z] = self.origin;
        let d = i32::from(index) * 3;
        [x + if self.right { 71 + d } else { -71 - d }, y + d, z + 4]
    }
}

impl Monster {
    /// 864B56 检查攻击五的命中声；864B79…864C60 仅控制席的攻击三命中后登记独立上勾特效。
    pub(super) fn looger_hit(&mut self, controller: bool, stuck: bool, now: i32) -> Result<()> {
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let Some(def) = self.data.looger.as_ref() else {
            return Ok(());
        };
        match self.data.skills[i].index {
            5 => self.native.sounds.push("R_C_UPPER_HIT"),
            3 if controller && !stuck => {
                self.objects.effects.push(def.upper.CreateDrawOnlyObject(
                    now,
                    self.position(),
                    self.right,
                )?);
            }
            _ => {}
        }
        Ok(())
    }

    /// 86563D 的动作表中第零、三槽有原攻击声，第四槽建立固定落点动画，第五槽共用气泡。
    fn enter_looger(&mut self, now: i32) -> Result<()> {
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let slot = self.data.skills[i].index;
        if matches!(slot, 0 | 3) {
            self.native.sounds.push("R_LOOGER_ATK");
        }
        if !matches!(slot, 4 | 5) {
            return Ok(());
        }
        let r = self.data.looger.as_ref().unwrap();
        let position = self.position();
        if slot == 5 {
            self.bones.as_mut().unwrap().call.order = true;
        }
        if slot == 4 {
            let b = self.bones.as_deref_mut().unwrap();
            *b = Bones {
                call: std::mem::take(&mut b.call),
                buff: std::mem::take(&mut b.buff),
                origin: position,
                right: self.right,
                ..Default::default()
            };
            self.native.sounds.push("R_LOOGER_THROW_BONE");
            let [x, y, _] = position;
            self.objects.effects.push(r.start.CreateDrawOnlyObject(
                now,
                [x + if self.right { 70 } else { -70 }, y, 0],
                self.right,
            )?);
        }
        for j in [slot - 3, 0] {
            self.objects
                .effects
                .push(r.balloons[j].AddDrawOnlyAniFromParent(now, position, [0; 3], self.right)?);
        }
        Ok(())
    }

    /// 86235A 首次严格超过 350ms 发两枚原骨。6C94AB 从直接创建者当前动画帧启动上升。
    pub(super) fn advance_bones(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        if !matches!(self.state,State::Attack(i) if self.data.skills[i].index==4) {
            return Ok(());
        }
        let elapsed = self.animation.frame_start_ms + self.animation.frame_elapsed_ms();
        let instance = self.bones.as_mut().unwrap();
        if party.controller && !instance.emitted && elapsed > 350 {
            instance.emitted = true;
            self.native.sounds.push("THROW_BONE_READY");
            let r = self.data.looger.as_ref().unwrap();
            let (def, level) = (r.bone.clone(), r.amount);
            let owner = self.identity();
            for n in 0..2 {
                let position = self.bones.as_ref().unwrap().position(n);
                self.native_stationary(
                    player,
                    party,
                    now,
                    owner,
                    def.clone(),
                    position,
                    self.right.into(),
                    level,
                    false,
                )?;
            }
        }
        let instance = self.bones.as_mut().unwrap();
        if GetAnimationFrameIndex(&self.animation) == Some(1) {
            if !instance.launched && party.controller {
                instance.launched = true;
                self.native.sounds.push("THROW_BONE");
            }
            for o in &mut self.objects.instances {
                o.bone_launch(GetAnimationFrameIndex(&self.animation), now)?;
            }
        }
        Ok(())
    }

    /// 15 按本轮两份实际坐标逐一登记。只接收本怪物控制席发送的四号动作。
    pub(super) fn receive_rising_bone(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        if self.master() != Some(sender)
            || self.hp <= 0
            || self.acknowledged
            || !matches!(self.state,State::Attack(i) if self.data.skills[i].index==4)
            || p.identity[1] == u16::MAX
        {
            return Ok(false);
        }
        let Some(r) = self.data.looger.as_ref() else {
            return Ok(false);
        };
        let b = self.bones.as_mut().unwrap();
        let Some(n) = (0..2).find(|&n| b.position(n) == p.position.map(i32::from)) else {
            return Ok(false);
        };
        if b.received & (1 << n) != 0 || p.parameter != r.amount || p.direction != b.right.into() {
            return Ok(false);
        }
        b.received |= 1 << n;
        self.install_stationary(p, r.bone.clone(), now)?;
        self.objects
            .instances
            .last_mut()
            .unwrap()
            .bone_launch(GetAnimationFrameIndex(&self.animation), now)?;
        Ok(true)
    }
}

impl Monster {
    /// 862470、862540 在 5052D0 之后，仅在实例时钟超过 +213C 一秒时叠画红色本体。
    pub fn ridge_overlay(&self, mut random: impl FnMut() -> u32) -> Option<([i32; 2], [u8; 4])> {
        let upper = self.bones.is_some()
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==3);
        if !self.shouting() && !upper {
            return None;
        }
        // 7A6728 初值零；4C2D45、4C3072 写入伪装时刻。
        let start = self.act_effects.hidden.map_or(self.created, |v| v.0);
        if self.last.unwrap_or(self.created).wrapping_sub(start) <= 1000 {
            return None;
        }
        // 8624DE 先抽 Y，再抽 X。AD5DD0 的模式二与单色共用 FF0000FF、C8FFFFFF。
        let dy = (random() & 7) as i32 - 4;
        let dx = (random() & 7) as i32 - 4;
        Some(([dx, dy], [255, 0, 0, 200]))
    }
}
