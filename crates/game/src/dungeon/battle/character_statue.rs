//! 8185A0 的职业雕像与 CNSoldier 共用接近、受击、等待和起身时钟。
use crate::global::animation::GetAnimationFrameIndex;
use super::*;
use crate::interval_timer::IntervalTimer;
use crate::passive_object::{ObjectDefinition, launch_jol};
use dnf_protocol::peer::StationaryObjectPacket;
struct Jol {
    def: Arc<ObjectDefinition>,
    spec: Arc<launch_jol::Parameters>,
}
use crate::particle_scene::GraphicSource;

pub(super) struct Parameters {
    pub(super) distance: i32,
    pub(super) broken: Arc<GraphicSource>,
    repeat: Option<i32>,
    jol: Option<Jol>,
}

impl Parameters {
    /// 81830F → B2FA10、B2FB10 只在格斗家构造时建立一次，初始次数上限为零。
    pub(super) fn repeat_timer(&self) -> Option<Box<IntervalTimer>> {
        self.repeat
            .map(|_| Box::new(IntervalTimer::new(0, 0, true, true)))
    }

    /// 8179D0 读取第零项，817170 的第二项只属于格斗家。
    pub(super) fn load(pvf: &Archive, id: u16, mob: &Doc) -> Result<Option<Box<Self>>> {
        if !(80..=84).contains(&id) {
            return Ok(None);
        }
        let row = mob.field("[int data]")?;
        Ok(Some(Box::new(Self {
            distance: row.integer(0)?,
            jol: if id == 82 {
                let mut words = [0; 5];
                for (i, v) in words.iter_mut().enumerate() {
                    *v = row.integer(i + 2)?.try_into()?;
                }
                let def = Arc::new(ObjectDefinition::load(pvf, 23008)?);
                let spec = launch_jol::Parameters::load(pvf, &def, words)?;
                Some(Jol { def, spec })
            } else {
                None
            },
            broken: crate::global::particle::CreateParticleCreater(pvf, "monster/characterstatue/particle/brokenparts.ptl")?,
            repeat: if id == 80 {
                Some(row.integer(1)?)
            } else {
                None
            },
        })))
    }
}

impl Monster {
    /// 816CB0 的脚步组只在运动中打开，换动作和中断时同时停止。
    pub(super) fn statue_enter(&mut self, previous: State) {
        if matches!(self.state, State::Attack(_)) {
            self.native.fired = false;
        }
        if previous == State::Moving {
            self.native.sound_groups.push((16, None));
        }
        if self.state == State::Moving {
            self.native
                .sound_groups
                .push((16, Some("G_WALK_FLOOR_LOOP")));
        }
    }

    /// 816D60 使普通雕像进入模式五，817290 的魔法师先保持距离再调整纵轴。
    pub(super) fn statue_mode(&mut self, target: bool, now: i32) -> Result<()> {
        let mage = self.info.monster_index == 82;
        if !mage {
            self.advance_native_ai_mode_base(target, now)?;
        }
        let mode = match self.native_ai_mode.mode {
            0 => {
                self.initialize_native_ai_mode(now)?;
                return Ok(());
            }
            1 if mage => {
                if target {
                    2
                } else {
                    15
                }
            }
            4 | 5 if !target => 13,
            4 | 13..=15 if target => {
                if mage {
                    1
                } else {
                    5
                }
            }
            _ => 0,
        };
        if mode != 0 {
            self.change_native_ai_mode(mode, now)?;
        }
        if mage {
            self.advance_native_ai_mode_base(target, now)?;
        }
        Ok(())
    }

    /// 817170 通过 B2FA40 写入间隔与次数，STUCK 也执行，后续接触不推迟已经启动的期限。
    pub(super) fn statue_contact(&mut self) {
        if let Some(timer) = &mut self.statue_repeat
            && let Some(delay) = self.data.statue.as_ref().and_then(|p| p.repeat)
        {
            timer.setParameter(delay, -1, true, false);
        }
    }

    /// 8170C0 在状态八查询实例计时器，+1AC 在每次到期时清空本轮命中，换招保留时钟。
    pub(super) fn advance_statue_repeat(&mut self, now: i32) {
        if matches!(self.state, State::Attack(_))
            && let Some(timer) = &mut self.statue_repeat
            && timer.isOnEvent(now.wrapping_sub(self.created))
        {
            self.consumed = false;
            self.champion_contacts.clear();
            self.grass_history.reset_for_attack();
        }
    }

    /// 8170C0 在公共攻击判定前查询格斗家命中时钟。
    pub(super) fn advance_statue(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        if party.controller
            && !self.native.fired
            && GetAnimationFrameIndex(&self.animation).is_some_and(|f| f > 2)
            && let Some((def, spec, position)) = self.statue_jol()
        {
            let direction = self.right.into();
            let (_, identity) = self.bind_stationary(
                player,
                party.summons,
                party.seat,
                now,
                def,
                position,
                direction,
                0,
            )?;
            let data = spec.data;
            self.objects
                .instances
                .last_mut()
                .unwrap()
                .install_jol(spec)?;
            self.native.fired = true;
            if !party.others.is_empty() {
                party.summons.created.push(
                    StationaryObjectPacket {
                        owner: Some(self.identity()),
                        identity,
                        index: 23008,
                        parameter: 0,
                        position: position.map(|v| v as i16),
                        direction,
                        data,
                    }
                    .message(),
                );
            }
        }
        self.advance_statue_repeat(now);
        Ok(())
    }
}

impl Monster {
    /// 817770 只读第零攻击槽，以怪物方向翻转 X，保留本体高度。
    fn statue_jol(&self) -> Option<(Arc<ObjectDefinition>, Arc<launch_jol::Parameters>, [i32; 3])> {
        let State::Attack(i) = self.state else {
            return None;
        };
        let jol = self.data.statue.as_ref()?.jol.as_ref()?;
        let [x, y, z] = self.position();
        (self.data.skills[i].index == 0).then(|| {
            (
                jol.def.clone(),
                jol.spec.clone(),
                [x + if self.right { 68 } else { -68 }, y, z + 60],
            )
        })
    }
    /// 69AE40 的创建者是雕像，不能使用父弹的被动对象域代替。
    pub(super) fn publish_jol(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        for child in std::mem::take(&mut self.objects.jol_explosions) {
            let direction = child.right.into();
            let index = child.definition.index.try_into()?;
            let (_, identity) = self.bind_stationary(
                player,
                party.summons,
                party.seat,
                now,
                child.definition,
                child.position,
                direction,
                0,
            )?;
            self.objects
                .instances
                .last_mut()
                .unwrap()
                .apply_creation_data(&child.data)?;
            if !party.others.is_empty() {
                party.summons.created.push(
                    StationaryObjectPacket {
                        owner: Some(self.identity()),
                        identity,
                        index,
                        parameter: 0,
                        position: child.position.map(|v| v as i16),
                        direction,
                        data: child.data,
                    }
                    .message(),
                );
            }
        }
        Ok(())
    }
}

impl Battle {
    /// 收到角色来源的同编号物件时留给角色分派，不让玩家数据冒用雕像的五项参数。
    pub fn receive_statue_jol(
        &mut self,
        sender: u16,
        body: &[u8],
        now: i32,
    ) -> Result<Option<bool>> {
        let header = dnf_protocol::peer::PassiveObjectHeader::decode(body)?;
        let Some(i) = self
            .monsters
            .iter()
            .position(|m| Some(m.identity()) == header.owner && matches!(m.info.monster_index,82|1091))
        else {
            return Ok(None);
        };
        if header.index == 23008 {
            let Ok(p) = StationaryObjectPacket::<10>::decode_body(body) else {
                return Ok(Some(false));
            };
            if !self.accepts_stationary(sender, &p) {
                return Ok(Some(false));
            }
            let m = &mut self.monsters[i];
            if m.huntress.is_some() {return m.receive_huntress_jol(sender,&p,now).map(Some);}
            let Some((def, spec, position)) = m.statue_jol() else {
                return Ok(Some(false));
            };
            if m.native.fired
                || m.master() != Some(sender)
                || m.hp <= 0
                || m.acknowledged
                || p.parameter != 0
                || p.position.map(i32::from) != position
                || p.direction != m.right.into()
                || p.data != spec.data
            {
                return Ok(Some(false));
            }
            m.install_stationary(&p, def, now)?;
            m.objects.instances.last_mut().unwrap().install_jol(spec)?;
            m.native.fired = true;
        } else if header.index == 23016 {
            let Ok(p) = StationaryObjectPacket::<4>::decode_body(body) else {
                return Ok(Some(false));
            };
            if !self.accepts_stationary(sender, &p) || p.parameter != 0 {
                return Ok(Some(false));
            }
            let m = &mut self.monsters[i];
            let Some(parent) = m.objects.instances.iter_mut().find(|o| {
                o.peer_id.is_some_and(|id| id[0] == p.identity[0])
                    && p.direction == o.motion.right.into()
                    && o.accepts_jol_explosion(p.position.map(i32::from), p.data)
            }) else {
                return Ok(Some(false));
            };
            let Some(def) = parent.mark_jol_explosion() else {
                return Ok(Some(false));
            };
            m.install_stationary(&p, def, now)?;
            m.objects
                .instances
                .last_mut()
                .unwrap()
                .apply_creation_data(&p.data)?;
        } else {
            return Ok(None);
        }
        Ok(Some(true))
    }
}
