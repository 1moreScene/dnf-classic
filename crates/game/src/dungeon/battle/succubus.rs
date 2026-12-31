//! CNAzuriness：872E70/872DB0 的静止三叉戟创建，6D0B30 经公共瞄准安装运动。
use crate::global::animation::GetAnimationFrameIndex;
use super::*;
use crate::passive_object::{AimTarget, ObjectDefinition};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};

pub(super) struct Parameters {
    object: Arc<ObjectDefinition>,
    frame: i32,
    height: i32,
}

#[derive(Default)]
pub(super) struct Instance {
    pub(super) armed: bool,
}

impl Parameters {
    /// 1061 是原工厂唯一的 CNAzuriness 登记；int 2 是创建高度，不是伤害或对象等级。
    pub(super) fn load(pvf: &Archive, index: u16, mob: &Doc) -> Result<Option<Arc<Self>>> {
        if index != 1061 {
            return Ok(None);
        }
        let row = mob.field("[int data]")?;
        Ok(Some(Arc::new(Self {
            object: Arc::new(ObjectDefinition::load(pvf, row.integer(0)?.try_into()?)?),
            frame: row.integer(1)?,
            height: row.integer(2)?,
        })))
    }
}

impl Monster {
    /// 872E70 在正常或重复进入原槽零后重新开放一次发射；退出攻击不制造一次新发射。
    pub(super) fn enter_azuriness(&mut self) {
        if self.data.azuriness.is_some()
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==0)
        {
            self.azuriness.armed = true;
        }
    }

    /// 872DB0 的 >= 帧门两端均消费标志及声音，仅控制者调用 +2CC，原偏移为前方 60、高度 int 2。
    pub(super) fn advance_azuriness(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        let Some(p) = self.data.azuriness.clone() else {
            return Ok(());
        };
        if !self.azuriness.armed
            || self.hp <= 0
            || self.acknowledged
            || !matches!(self.state,State::Attack(i) if self.data.skills[i].index==0)
            || GetAnimationFrameIndex(&self.animation).map_or(-1, |f| f as i32) < p.frame
        {
            return Ok(());
        }
        self.azuriness.armed = false;
        if party.controller {
            let [x, y, z] = self.position();
            self.objects
                .install_native_scene(self.identity(), self.objects.snapshot());
            self.native_stationary(
                player,
                party,
                now,
                self.identity(),
                p.object.clone(),
                [x + if self.right { 60 } else { -60 }, y, z + p.height],
                self.right.into(),
                0,
                false,
            )?;
        }
        self.native.sounds.push("SUCCUBUS_HIT_01");
        Ok(())
    }

    /// 4E43F0 从来源的同一对象序列筛选有效敌人；几何来自对象实际足迹和静态身高。
    pub(super) fn initialize_native_projectiles(
        &mut self,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        apcs: &[Apc],
        now: i32,
    ) -> Result<()> {
        if !self.objects.has_pending_aim() {
            return Ok(());
        }
        let me = self.instance_candidate();
        let scene = player.objects.action_scene();
        let subject = crate::action::Subject {
            me,
            objects: scene,
            frame: 0,
            master: me.master,
            hit: None,
            removed: None,
            attacker: None,
        };
        let targets = subject
            .enemies()
            .filter_map(|c| match c.key {
                crate::action::Key::Character(identity) => std::iter::once(player)
                    .chain(party.others.iter().copied())
                    .chain(apcs.iter().map(|a| &a.player))
                    .find(|p| p.runtime.network_identity == Some(identity))
                    .and_then(|p| AimTarget::character(&p.runtime)),
                crate::action::Key::Monster(identity) => party
                    .before
                    .iter()
                    .chain(party.after)
                    .find(|m| m.identity() == identity)
                    .map(|m| AimTarget::bounds(m.position(), m.data.width, m.hit_height())),
                _ => None,
            })
            .collect::<Vec<_>>();
        self.objects
            .initialize_aimed_projectiles(&targets, self.right, !self.acknowledged, now)
    }
}

impl Battle {
    /// 原静止 15 没有 PTL；先装配本体和附层，再接收控制端随后发送的 09。
    pub fn receive_azuriness(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        if p.index != 30516 {
            return Ok(None);
        }
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.local_actor()
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || !p.direction.horizontal()
            || p.parameter != 0
        {
            return Ok(Some(false));
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && !m.acknowledged
                && m.data.azuriness.is_some()
        }) else {
            return Ok(Some(false));
        };
        let source = m.data.azuriness.as_ref().unwrap();
        if source.object.index != u32::from(p.index) || i32::from(p.position[2]) < source.height {
            return Ok(Some(false));
        }
        let def = source.object.clone();
        let owner = m.identity();
        let attack = m.attack_values();
        m.objects.install_native_scene(owner, m.objects.snapshot());
        let previous = std::mem::replace(&mut m.objects.remote, true);
        let result = m.objects.create_at_level(
            def,
            p.position.map(f32::from),
            p.direction.initial_right(),
            now,
            0,
        );
        m.objects.remote = previous;
        result?;
        let o = m.objects.instances.last_mut().context("missing trident")?;
        o.receive_projectile(p.identity);
        o.inherit_monster(&attack);
        o.set_monster_creator(owner);
        Ok(Some(true))
    }
}
