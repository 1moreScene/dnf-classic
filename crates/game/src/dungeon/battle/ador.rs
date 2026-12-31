//! CNAdor2 的 827B80→827690、825060 与 824510；来源 EQU 由公共临时装备列表处理。
use dnf_pvf::equipment::change_status as stat;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::IsBoss;
use super::*;

pub(super) struct Parameters {
    fury: i32,
    explosion: Arc<crate::passive_object::ObjectDefinition>,
    pub(super) feedback: crate::object_feedback::CommandFeedback,
    pub(super) eat: Motion,
}

impl Battle {
    /// 825080先验证包头控制者；真正0D受体来自正文首身份，第二身份必须仍是已登记的活动对象。
    pub(super) fn apply_ador_message(
        &mut self,
        sender: u16,
        p: &dnf_protocol::peer::MonsterMessagePacket,
        player: &PlayerCharacter,
        now: i32,
    ) -> Result<bool> {
        if p.controller != sender
            || !self.roster.members.contains(&Some(sender))
            || p.command != 0x0e
        {
            return Ok(false);
        }
        let Some(header) = self.monsters.iter().position(|m| {
            m.identity() == p.object
                && !m.acknowledged
                && m.master() == Some(sender)
                && m.data.ador.is_some()
        }) else {
            return Ok(false);
        };
        let Ok(words) = p
            .arguments
            .iter()
            .map(|&v| u16::try_from(v))
            .collect::<std::result::Result<Vec<_>, _>>()
        else {
            return Ok(false);
        };
        let [a, b, c, d] = words.as_slice() else {
            return Ok(false);
        };
        let first = [*a, *b];
        let active = [*c, *d];
        let Some(receiver) = self
            .monsters
            .iter()
            .position(|m| m.identity() == first && !m.acknowledged && m.data.ador.is_some())
        else {
            return Ok(false);
        };
        let target = if player.runtime.network_identity == Some(active) {
            super::native_scene::character(
                player,
                crate::action::Kind::Character(0),
                player.runtime.combat_team(),
            )
            .map(|t| t.candidate)
        } else if let Some(m) = self
            .monsters
            .iter()
            .find(|m| m.identity() == active && !m.acknowledged)
        {
            Some(m.instance_candidate())
        } else if let Some(a) = self
            .apcs
            .iter()
            .find(|a| a.identity() == active && !a.acknowledged)
        {
            super::native_scene::character(&a.player, crate::action::Kind::Apc, a.team)
                .map(|t| t.candidate)
        } else {
            self.monsters[header]
                .vapor
                .scene
                .iter()
                .find(|c| {
                    c.network == Some(active)
                        && matches!(
                            c.kind,
                            crate::action::Kind::Character(_)
                                | crate::action::Kind::Apc
                                | crate::action::Kind::Monster(_)
                        )
                        && self.target_registry.contains(c.key)
                })
                .copied()
        };
        let Some(target) = target else {
            return Ok(false);
        };
        self.monsters[receiver].notify_ador(0x0d, Some(target), now)?;
        self.monsters[header].ador_command_feedback(false, now)?;
        Ok(true)
    }

    /// 怪物可能先被世界表移除再消费音频；保留注销时捕获的原身份和位置，避免循环声泄漏。
    pub fn take_object_audio(&mut self) -> Vec<([u16; 2], i32, i32, Option<&str>)> {
        let mut output: Vec<([u16; 2], i32, i32, Option<&str>)> = std::mem::take(&mut self.retired_audio);
        for monster in &mut self.monsters {
            let identity = monster.identity();
            let x = monster.position()[0];
            output.extend(
                monster
                    .object_audio()
                    .map(|(group, sound)| (identity, x, group, sound)),
            );
            if let Some(sound) = monster.data.reaction.damage_sound.as_deref() {
                output.extend(std::iter::repeat_n(
                    (identity, x, -1, Some(sound)),
                    std::mem::take(&mut monster.reaction.pending_sounds),
                ));
            }
            output.extend(monster.ai_sound.drain(monster.data.ai_sound.as_deref()).map(|(group, tag)| (identity, x, group, Some(tag))));
        }
        output
    }
}

#[derive(Default)]
pub(super) struct Instance {
    pub(super) decoy: super::ador_decoy::Instance,
    pub(super) fury: i32,
    pub(super) frenzy_since: i32,
    pub(super) hit_since: Option<i32>,
    pub(super) hit_guard: bool,
    pub(super) explode: bool,
    explosion_created: bool,
    pub(super) goal: [i32; 2],
}

impl Parameters {
    /// 82A810 经 43E640 读取 int 0，缺项返回零；只有 -1 将 +30B0 初始化为零。
    pub(super) fn load(pvf: &Archive, index: u16, doc: &Doc,motion:impl Fn(&str,usize)->Result<Option<Motion>>) -> Result<Option<Arc<Self>>> {
        if !crate::passive_object::native_rtti::ador2(index.into()) {
            return Ok(None);
        }
        let value = doc
            .last("[int data]")
            .filter(|row| !row.values.is_empty())
            .map(|row| row.integer(0))
            .transpose()?
            .unwrap_or(0);
        Ok(Some(Arc::new(Self {
            fury: if value == -1 { 0 } else { -1 },
            explosion: Arc::new(crate::passive_object::ObjectDefinition::load(pvf, 40008)?),
            feedback: crate::object_feedback::CommandFeedback::load(pvf)?,
            eat: motion("[etc motion]",0)?.context("missing CNAdor EatDecoy motion")?,
        })))
    }
}

/// 825060 在基类之后只改有目标的 13/14/15 与失去目标的 4；模式七保留基础路径。
pub(super) fn transition(mode: i32, target: bool, fury: i32) -> Option<i32> {
    if fury == 2 || mode == 7 {
        return None;
    }
    match (mode, target) {
        (4, false) => Some(13),
        (13..=15, true) => Some(4),
        _ => None,
    }
}

/// 827690 先将当前及最大生命分别存 f32，再用 D2AE78 的原浮点常量比较。
pub(super) fn low_health(hp: i32, maximum: i32) -> bool {
    f64::from(hp as f32) <= f64::from(maximum as f32) * f64::from(0.15_f32)
}

impl Monster {
    /// 827940 和 848E21 共用对象创建，8483B0 的 30055 与 848820 覆盖后的 40008 不混用。
    fn explosion_source(&self)->Option<(Arc<crate::passive_object::ObjectDefinition>,i32)>{
        if self.ordinary_goblin_bomb() {
            return Some((self.data.attack_motion.stationary[&30055].clone(), 0));
        }
        if let Some(level)=self.ivan_level(){
            return Some((self.data.attack_motion.stationary[&40008].clone(),level));
        }
        self.data.ador.as_ref().map(|p|(p.explosion.clone(),10))
    }

    /// B48940 到期后只查已登记对象；注销对象消费队列而不再进入派生 +4 回调。
    pub(super) fn advance_native_notifications(&mut self, now: i32) -> Result<()> {
        for command in self.notification_events.drain_ready(now) {
            if !self.acknowledged {
                if command == 0 {
                    self.resurrection_protected = false;
                } else if command == 9 {
                    self.change_native_ai_mode(13, now)?;
                } else if self.ordinary_goblin_bomb() {
                    self.goblin_notification(command, now)?;
                } else if self.ivan_level().is_some() {
                    self.ivan_notification(command,now)?;
                } else {
                    self.notify_ador(command, None, now)?;
                }
            }
        }
        Ok(())
    }

    /// 827940 的三种内部通知；0D 直接写目标指针，不触发500E20的时钟/+670/20h。
    pub(super) fn notify_ador(
        &mut self,
        command: i32,
        target: Option<crate::action::Candidate>,
        now: i32,
    ) -> Result<()> {
        if self.data.ador.is_none() {
            return Ok(());
        }
        match command {
            0x0d => {
                self.control.target = target.map(|c| c.key);
                let position = target.map_or_else(|| self.position(), |c| c.position);
                self.ador.goal = [position[0], position[1]];
                self.change_native_ai_mode(20, now)?;
                self.ador_command_feedback(true, now)?;
                self.notification_events.schedule(now, 500, 0x0f);
            }
            0x0f if self.ador.fury == 0
                && !IsBoss(self.info.monster_type)
                && !crate::combat::is_champion(self.info.monster_type) =>
            {
                self.sight = None;
                self.change_native_ai_mode(7, now)?;
                self.ador.frenzy_since = now;
                self.ador.fury = 1;
                for (index, enabled) in [(0, false), (1, false), (2, true)] {
                    if let Some(slot) = self.data.attack_slot(index) {
                        self.attack_timers[slot].set_enabled(enabled);
                    }
                }
                self.set_native_ai_destination(self.ador.goal, now)?;
                self.multiply_native_attribute(stat::MOVE_SPEED, 3.);
            }
            0x0e => self.ador.explode = true,
            _ => {}
        }
        Ok(())
    }

    /// 命令与接收图形按独立世界节点登记；来源朝向和主体换招均不改图形创建时的方向/差值。
    pub(super) fn ador_command_feedback(&mut self, received: bool, now: i32) -> Result<()> {
        let Some(parameters) = self.data.ador.clone() else {
            return Ok(());
        };
        let identity = self.identity();
        let position = self.position();
        let height = self.hit_height();
        parameters.feedback.play(
            received,
            &mut self.objects,
            identity,
            position,
            height,
            self.data.floating_height,
            [0; 2],
            now,
        )
    }

    /// 824120 在公共资源初始化后立即通过 +6DC→500D20 设置 AI 模式。
    pub(super) fn init_ador(&mut self, now: i32) -> Result<()> {
        let Some(parameters) = &self.data.ador else {
            return Ok(());
        };
        self.ador.fury = parameters.fury;
        self.initialize_native_ai_mode(now)
    }

    /// 8278A0/827800 和 849620/8496D0 都在进入和退出模式七时交换两槽，保留原冷却。
    pub(super) fn frenzy_mode_changed(&mut self, previous: i32, next: i32) {
        if self.data.ador.is_none() && !self.ivan() && !self.ordinary_goblin_bomb() {
            return;
        }
        for (mode, enabled) in [(previous, true), (next, false)] {
            if mode != 7 {
                continue;
            }
            for (index, enabled) in [(0, enabled), (1, !enabled)] {
                if let Some(slot) = self.data.attack_slot(index) {
                    self.attack_timers[slot].set_enabled(enabled);
                }
            }
        }
    }

    /// 与其余 IRDMonster 派生类共享基础 +60C、状态提交和移动模式，不在具体编号分支发起寻路。
    pub(super) fn advance_ador_ai(&mut self, target: bool, now: i32) -> Result<bool> {
        if self.data.ador.is_none() || self.ador.fury == 2 {
            return Ok(false);
        }
        self.advance_native_ai_mode_base(target, now)?;
        if let Some(mode) = transition(self.native_ai_mode.mode, target, self.ador.fury) {
            self.change_native_ai_mode(mode, now)?;
        }
        if self.native_ai_mode.mode==7 {Ok(false)} else {self.advance_ador_decoy_ai(now)}
    }

    /// 824510 的 +268 在 STUCK 时同样调用；首次普通攻击接触启动独立的一百毫秒窗口。
    pub(super) fn ador_contact(&mut self, now: i32) {
        if self.data.ador.is_some()
            && !self.ador.hit_guard
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==0)
        {
            self.ador.hit_since = Some(now);
        }
    }

    /// 82B270 每次进入攻击读取原声音表，退出攻击不补发未声明的攻击命中声音。
    pub(super) fn enter_ador(&mut self, now: i32) {
        // 849B90…849BD5 仅在进入状态八的原槽一时排入通知十四。伊凡有即时覆盖。
        if self.ordinary_goblin_bomb()
            && matches!(self.state, State::Attack(i) if self.data.skills[i].index == 1)
        {
            self.notification_events.schedule(now, 400, 14);
        }
        if self.data.ador.is_none() {
            return;
        }
        self.enter_ador_decoy();
        if let State::Attack(i) = self.state {
            match self.data.skills[i].index {
                0 => self
                    .native
                    .sound_groups
                    .push((-1, Some("FIRESOUL_ATK_1_READY"))),
                1 => self
                    .native
                    .sound_groups
                    .push((-1, Some("FIRESOUL_ATK_2_READY"))),
                2 if self.ador.fury > 0 => self.notification_events.schedule(now, 400, 0x0e),
                _ => {}
            }
        }
    }

    /// 826E00 和 848470 在模式七调用 AD7F30。仅对主体 ANI 追加红色单色层。
    pub fn frenzy_color(&self) -> Option<[u8; 4]> {
        if let Some(color)=self.zealot_color() {return Some(color)}
        if self.native_ai_mode.mode != 7
            || (self.data.ador.is_none() && (!(self.ivan() || self.ordinary_goblin_bomb()) || self.act_destroyed || self.hp <= 0))
        {
            return None;
        }
        let age = self
            .last
            .unwrap_or(self.created)
            .wrapping_sub(self.ador.frenzy_since);
        let alpha = if (age as u32) < 700 {
            GetUniformVelocity(100., 220., age, 700) as u8
        } else {
            220
        };
        Some([255, 0, 0, alpha])
    }

    /// 827B80 严格超过一百毫秒才清历史；827690 在对象时钟 +50 上记录模式七的起点。
    pub(super) fn advance_ador(&mut self, now: i32) -> Result<()> {
        if self.data.ador.is_none() || self.acknowledged {
            return Ok(());
        }
        if self.state_packet().state == 0 {
            self.ador.hit_guard = false;
        }
        if self
            .ador
            .hit_since
            .is_some_and(|since| now.wrapping_sub(since) > 100)
        {
            self.consumed = false;
            self.grass_history.reset_for_attack();
            self.ador.hit_since = None;
            self.ador.hit_guard = true;
        }
        if self.native_ai_mode.mode != 7 && low_health(self.hp, self.max_hp()) {
            self.change_native_ai_mode(7, now)?;
            self.ador.frenzy_since = now;
        }
        if self.ador.fury > 0 && self.ador.fury != 2 {
            let here = self.position();
            // 827729 使用整数纵轴投影；平方和先转f32，再由原x87开方及CRT截断。
            let x = here[0].wrapping_sub(self.ador.goal[0]);
            let y = here[1].wrapping_sub(self.ador.goal[1]).wrapping_mul(100)
                / crate::particle::SCALE[1];
            let square = x.wrapping_mul(x).wrapping_add(y.wrapping_mul(y));
            if crate::numeric::truncate_i32(f64::from(square as f32).sqrt()) < 100 {
                self.notification_events.schedule(now, 400, 0x0e);
                self.ador.fury = 2;
                self.set_native_attribute_multiplier(stat::MOVE_SPEED, 0.);
                self.walking_velocity = [0.; 2];
            }
            if self.native_ai_mode.mode != 25 {
                self.set_native_ai_destination(self.ador.goal, now)?;
            }
        }
        // 8272D0 在基类更新后只执行一次循环声和出生声，标志属于实例。
        self.start_spirit_audio("FIRESOUL_01_LOOP","FIRESOUL_CREATE");
        Ok(())
    }

    /// 8272D0 将循环声绑定到第十六组，出生声单独播放一次。
    pub(super) fn start_spirit_audio(&mut self, ambient: &'static str, creation: &'static str) {
        if !std::mem::replace(&mut self.native.spirit_started, true) {
            self.native.sound_groups.extend([(16, Some(ambient)), (-1, Some(creation))]);
            self.native.spirit_loop = true;
        }
    }

    /// 8241A0 在自身注销通知移除十六组，双字身份保留各火焰精灵各自的循环声。
    pub fn object_audio(&mut self) -> impl Iterator<Item = (i32, Option<&'static str>)> {
        self.stop_ai_sound();
        if self.acknowledged || self.hp <= 0 {
            self.stop_robot_clock();
            self.stop_rx78_sound();
            self.stop_lantern_sound();
            self.stop_chilling();
        }
        if self.acknowledged && self.native.spirit_loop {
            self.native.sound_groups.push((16, None));
            self.native.spirit_loop = false;
        }
        self.native.sound_groups.drain(..)
    }
}

impl Battle {
    /// B48E50 → 827940 先在各端震动，4FA8F0 内部控制门只允许来源控制席生成独立 15。
    pub(super) fn dispatch_native_notifications(
        &mut self,
        player: &mut PlayerCharacter,
        networked: bool,
        now: i32,
    ) -> Result<()> {
        let local = self.local_actor();
        let seat = self
            .roster
            .members
            .iter()
            .position(|v| *v == Some(local))
            .context("missing notification seat")? as u8;
        for m in &mut self.monsters {
            m.advance_native_notifications(now)?;
            if !std::mem::take(&mut m.ador.explode) || m.acknowledged {
                continue;
            }
            let (definition,level)=m.explosion_source().context("missing explosion parameters")?;
            let mut position = m.position();
            // 848DEA 没有 827940 的振屏。
            if !m.ordinary_goblin_bomb() {
                m.objects.outputs.push((0, position, m.right, crate::action::Command::Shake([8, 500])));
            }
            if m.master() != Some(local) || m.ador.explosion_created {
                continue;
            }
            position[2] = position[2].wrapping_add(50);
            m.publish_stationary(
                player,
                &mut self.summons,
                seat,
                networked,
                now,
                m.identity(),
                definition,
                position,
                m.right.into(),
                level,
                false,
            )?;
            m.ador.explosion_created = true;
            m.act_destroyed = true;
            if m.is_map_monster() {
                m.request_act_destroy(now)?;
            } else {
                if networked {
                    self.summons
                        .removed
                        .push(dnf_protocol::peer::ObjectMessage::Destroy(m.identity()).message()?);
                }
                m.retire_immediately(now)?;
            }
        }
        Ok(())
    }

    /// 827940 的方向四在 4FA8F0 解析为来源朝向。按来源身份核对，保留其他创建者的 40008 分派。
    pub fn receive_ador_explosion(
        &mut self,
        sender: u16,
        p: &dnf_protocol::peer::StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        if !matches!(p.index, 30055 | 40008) {
            return Ok(None);
        }
        let Some(index) = self
            .monsters
            .iter()
            .position(|m| Some(m.identity()) == p.owner && m.explosion_source().is_some())
        else {
            return Ok(None);
        };
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.local_actor()
            || p.identity[0] != dnf_protocol::peer::passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || self.summons.retired.contains(&p.identity)
            || u32::from(p.index) != self.monsters[index].explosion_source().unwrap().0.index
            || p.parameter != self.monsters[index].explosion_source().unwrap().1
            || !p.direction.horizontal()
        {
            return Ok(Some(false));
        }
        let m = &mut self.monsters[index];
        if m.acknowledged || m.ador.explosion_created || m.master() != Some(sender) {
            return Ok(Some(false));
        }
        let (def,_) = m.explosion_source().unwrap();
        let owner = m.identity();
        let stats = m.attack_values();
        m.objects.install_native_scene(owner, m.objects.snapshot());
        let remote = std::mem::replace(&mut m.objects.remote, true);
        let result = m.objects.create_at_level(
            def,
            p.position.map(f32::from),
            p.direction.initial_right(),
            now,
            p.parameter,
        );
        m.objects.remote = remote;
        result?;
        let o = m
            .objects
            .instances
            .last_mut()
            .context("missing Ador explosion")?;
        o.receive_projectile(p.identity);
        o.inherit_monster(&stats);
        o.set_monster_creator(owner);
        m.ador.explosion_created = true;
        Ok(Some(true))
    }
}
