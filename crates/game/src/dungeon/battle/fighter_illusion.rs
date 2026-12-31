//! CNFighterIllusion DF5F44。16h 仍走房间召唤工厂，附层和独立消失动画各自回收。
use crate::global::animation::IsEnd;
use crate::global::object::IsMyControlObject;
use crate::global::skill::{GetIntData, GetSkill};
use super::*;
use crate::{
    jobs::fighter::illusion::{BOMB, MONSTER},
    passive_object::{EffectClip, ObjectDefinition, ObjectSpawn, StationaryCreation},
};
use dnf_protocol::peer::SummonPacket;
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};

pub(super) struct Parameters {
    destroy: [EffectClip; 2],
    pub(super) attack: Option<AttackInfo>,
    explosion: Option<Arc<ObjectDefinition>>,
}

impl Parameters {
    /// 7D597E、7D566C 从 MOB 取三个附加动作，7D57FA 和 7D58C1 另建两个独立图形。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
        extra: &mut BTreeMap<usize, Motion>,
        attack: impl FnOnce() -> Result<String>,
    ) -> Result<Option<Box<Self>>> {
        if !matches!(id, MONSTER | BOMB) {
            return Ok(None);
        }
        for index in 0..3 {
            extra.insert(
                index,
                motion("[etc motion]", index)?.context("missing FighterIllusion motion")?,
            );
        }
        Ok(Some(Box::new(Self {
            attack: if id == BOMB {
                Some(AttackInfo::from_monster_script(&pvf.read(&attack()?)?, 1)?)
            } else {
                None
            },
            explosion: if id == BOMB {
                Some(Arc::new(ObjectDefinition::load(pvf, 46004)?))
            } else {
                None
            },
            destroy: [
                EffectClip::load(pvf, "monster/fighter/animation/illusiondestroyeffect.ani")?,
                EffectClip::load(pvf, "monster/fighter/animation/illusiondestroy.ani")?,
            ],
        })))
    }
}

impl Monster {
    /// 7D53C0 查来源技能写 +3008，出生附层只在对象登记时启动一次。
    fn initialize_illusion(&mut self, duration: i32, now: i32) -> Result<()> {
        self.illusion_duration = Some(duration);
        self.native.sounds.push("KENSIN_APPEAR");
        let glow = self
            .data
            .extra_motion(0)
            .context("missing IllusionCreateEffect")?;
        Self::attach_layer(&mut self.attached, glow, 1, [0; 2], now)
    }

    /// 7D55D0 双方各自切换主体和光效，只有控制者在期限到达或来源注销时请求死亡。
    pub(super) fn advance_illusion(&mut self, controller: bool, now: i32) -> Result<()> {
        let Some(duration) = self.illusion_duration else {
            return Ok(());
        };
        if self.state != State::Waiting || self.hp <= 0 {
            return Ok(());
        }
        if controller && (now.wrapping_sub(self.created) >= duration || self.source().is_none()) {
            self.switch(State::Down, now)?;
            self.hp = 0;
            return Ok(());
        }
        if IsEnd(&self.animation) && self.attack_motion.extra.is_none() {
            self.set_extra(1, now, &mut Vec::new())?;
            let glow = self
                .data
                .extra_motion(2)
                .context("missing IllusionEffect")?;
            Self::attach_layer(&mut self.attached, glow, 1, [0; 2], now)?;
        }
        Ok(())
    }

    /// 7D5440 的等级来自创建分身时的 +3010；静态缩放和等级列由来源角色提供。
    fn explosion_packet(&self, p: &mut PlayerCharacter) -> Option<StationaryObjectPacket<2>> {
        let owner = self.source()?;
        if p.runtime.network_identity != Some(owner) || self.illusion_rank <= 0 {
            return None;
        }
        let skill = GetSkill(&p.runtime.skills, crate::jobs::fighter::illusion::EXPLOSION)?;
        let m = &mut p.skill_environment.modifier;
        let mut pos = self.position();
        pos[2] += 50;
        Some(StationaryObjectPacket {
            identity: [u16::MAX; 2],
            owner: Some(owner),
            index: 46004,
            parameter: skill.damage_data(0, self.illusion_rank, true, Some(m)),
            direction: self.right.into(),
            position: pos.map(|v| v as i16),
            data: (GetIntData(skill, 0, Some(m)) as u16).to_le_bytes(),
        })
    }

    /// 4FA3A0 指定施放者为真正来源，独立爆炸不随 60040 的 17h 提前回收。
    fn install_explosion(
        &mut self,
        p: &mut PlayerCharacter,
        packet: StationaryObjectPacket<2>,
        now: i32,
        remote: bool,
    ) -> Result<()> {
        let definition = self
            .data
            .illusion
            .as_ref()
            .and_then(|d| d.explosion.clone())
            .context("missing LightExplosion")?;
        let spawn = ObjectSpawn {
            definition,
            level: packet.parameter,
            master: packet.owner.map(crate::action::Key::Character),
        };
        let [net, uid] = packet.identity;
        let handle = p.objects.stationary_with_binding(
            spawn,
            packet.position.map(i32::from),
            self.right,
            now,
            remote.then_some((net, Some(uid))),
        )?;
        let o = p
            .objects
            .instances
            .iter_mut()
            .find(|o| o.id == handle)
            .context("missing LightExplosion object")?;
        o.apply_creation_data(&packet.data)?;
        if !remote {
            o.stationary_creation = Some(Box::new(StationaryCreation::Scaled(packet)));
        }
        self.illusion_rank = 0;
        self.consumed = true;
        Ok(())
    }

    /// 7D56F0 的 +268 不检查 STUCK。一次有效接触只创建一个爆炸，超时路径只调用 7D5550。
    pub(super) fn detonate_illusion(&mut self, p: &mut PlayerCharacter, now: i32) -> Result<bool> {
        let Some(packet) = self.explosion_packet(p) else {
            return Ok(false);
        };
        self.install_explosion(p, packet, now, false)?;
        self.switch(State::Down, now)?;
        self.hp = 0;
        Ok(true)
    }

    /// 7D5799 在状态五创建两个独立的 51F090 图形。17h 注销本体不能截断它们。
    pub(super) fn end_illusion(&mut self, now: i32) -> Result<()> {
        let Some(data) = &self.data.illusion else {
            return Ok(());
        };
        self.attached.clear();
        for clip in &data.destroy {
            self.objects
                .effects
                .push(clip.CreateDrawOnlyObject(now, self.position(), self.right)?);
        }
        self.native.sounds.push("KENSIN_DISAPPEAR");
        if let Some(death) = &mut self.death {
            death.action = 0;
            death.finished = true;
        }
        Ok(())
    }
}

impl Battle {
    /// 94500B 按来源、位置和本次 16h 的工厂实参匹配分身，拒绝重复 15h 与冒用物件号。
    pub fn receive_illusion_explosion(
        &mut self,
        p: &mut PlayerCharacter,
        seat: u8,
        packet: StationaryObjectPacket<2>,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(&p.runtime)
            || packet.identity[0] != passive_network(seat)
            || packet.identity[1] == u16::MAX
            || p.objects
                .instances
                .iter()
                .any(|o| o.peer_id == Some(packet.identity))
        {
            return Ok(false);
        }
        for monster in self
            .monsters
            .iter_mut()
            .filter(|m| m.illusion_rank > 0 && !m.acknowledged)
        {
            let Some(mut expected) = monster.explosion_packet(p) else {
                continue;
            };
            expected.identity = packet.identity;
            if expected == packet {
                monster.install_explosion(p, packet, now, true)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 6F79CE 每个位置调用一次 +2DC，使用角色席位域自动分配，禁止观察端本地重建。
    pub(super) fn resolve_fighter_illusions(
        &mut self,
        pvf: &Archive,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        if !IsMyControlObject(&player.runtime) {
            return Ok(());
        }
        let Some(mut cast) = player.illusion_cast().and_then(|slot| slot.take()) else {
            return Ok(());
        };
        let source = [0x111, self.local_actor()];
        let team = self
            .roster
            .group(source[1])
            .context("missing FighterIllusion team")?;
        while let Some(packet) = cast.next_packet(source, team, [u16::MAX; 2], map) {
            let ids = self.summon(pvf, map, player, packet, now)?;
            self.install_illusion(ids[0], cast.duration, now)?;
        }
        Ok(())
    }

    /// 模板共享，持续时间与动作时钟保存在本次分身实例。
    pub(super) fn install_illusion(
        &mut self,
        identity: [u16; 2],
        duration: i32,
        now: i32,
    ) -> Result<()> {
        self.monsters
            .iter_mut()
            .find(|m| m.identity() == identity)
            .context("missing FighterIllusion instance")?
            .initialize_illusion(duration, now)
    }

    /// 先验证 05 对应的原始位置、等级与顺序，只有成功登记后才能核销一份创建资格。
    pub(super) fn check_illusion(
        &self,
        player: &PlayerCharacter,
        packet: &SummonPacket,
        sender: u16,
        map: &CNRDMap,
    ) -> Option<crate::jobs::fighter::illusion::Cast> {
        let mut cast = player.illusion_cast()?.get()?;
        let row = packet.monsters.first()?;
        let expected = cast.next_packet(
            [0x111, sender],
            self.roster.group(sender)?,
            row.identity,
            map,
        )?;
        (expected == *packet).then_some(cast)
    }
}
