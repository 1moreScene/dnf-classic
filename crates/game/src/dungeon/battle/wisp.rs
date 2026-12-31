//! CNWisp +194 → 828090。最近的一件合格物件决定本实例的唯一一次复制，不走攻击槽。
use super::*;
use crate::passive_object::{PassiveObject, reflection::ProjectileSnapshot};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket, passive_network},
};

type Packet = PassiveObjectPacket<ParticleMovement>;

/// 824B00 排除不属于光系的物件。82815A 用严格小于，82818F 等距保留先登记者。
fn nearest<'a>(
    p: [i32; 3],
    worlds: impl Iterator<Item = &'a ObjectWorld>,
) -> Option<&'a PassiveObject> {
    worlds
        .flat_map(|w| &w.instances)
        .filter(|o| o.wisp_light_source())
        .map(|o| (crate::global::motion::GetDistanceObject(p, o.position(), false), o))
        .filter(|&(distance, _)| distance < 500)
        .min_by_key(|&(distance, _)| distance)
        .map(|(_, o)| o)
}

impl Monster {
    /// 82B254 仅在构造时清 +30E4。改变状态、控制席或撤掉上一个物件均不重置。
    fn is_wisp(&self) -> bool {
        self.data
            .lower_spirit
            .as_ref()
            .is_some_and(|p| p.class == lower_spirit::Class::Wisp)
    }

    /// 8281CC 读精灵自己的 +47C，含召唤物队伍。
    fn light_scale(&self) -> f32 {
        if self.team() <= 11 { 0.5 } else { 0.03 }
    }

    /// 94500B 的追加数据为空，不复用角色蓄力或精通。94505D 在派生类初始化后只乘固定伤害。
    fn install_light(
        &mut self,
        shot: &ProjectileSnapshot,
        p: &Packet,
        now: i32,
        remote: bool,
    ) -> Result<()> {
        let scale = self.light_scale();
        self.install_projectile_snapshot(shot, p, 0, now, remote)?
            .scale_fixed_damage(scale);
        self.native.wisp_light_used = true;
        Ok(())
    }

    /// 828090 在 8272D0 前执行。8281F2 与 8281FF 即使没有活动粒子也会跳往置位分支。
    pub(super) fn advance_wisp_light(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        objects: Option<&ObjectWorld>,
        now: i32,
    ) -> Result<()> {
        if !party.controller
            || !self.is_wisp()
            || self.native.wisp_light_used
            || self.hp <= 0
            || self.acknowledged
        {
            return Ok(());
        }
        let worlds = objects
            .into_iter()
            .chain(std::iter::once(&player.objects))
            .chain(party.others.iter().map(|p| &p.objects))
            .chain(apcs.iter().map(|a| &a.player.objects))
            .chain(
                party
                    .before
                    .iter()
                    .chain(std::iter::once(&*self))
                    .chain(party.after.iter())
                    .map(|m| &m.objects),
            );
        let Some(source) = nearest(self.position(), worlds) else {
            return Ok(());
        };
        if !source.is_projectile() {
            self.native.wisp_light_used = true;
            return Ok(());
        }
        let shot = source.projectile_snapshot(now)?;
        let net = passive_network(party.seat);
        let used = self
            .objects
            .instances
            .iter()
            .filter_map(|o| o.network_identity().map(|v| v[1]))
            .collect();
        let id = [net, summon::allocate(player, &used)?];
        let p = shot.launch(self.identity(), id, self.position(), self.right)?;
        self.install_light(&shot, &p, now, false)?;
        player.objects.summon_ids.insert(id[1]);
        party.summons.shots.insert(id);
        if !party.others.is_empty() {
            // 同反射物一样先发布来源的 06，再发 15，最后才允许 17 注销。
            self.sync.reflected.push(PeerMessage {
                kind: 2,
                opcode: CREATE_PASSIVE_OBJECT,
                body: p.encode_scaled_particle(self.light_scale())?,
            });
            self.objects.published.insert(id);
        }
        Ok(())
    }
}

impl Battle {
    /// 944E75 只允许本房实际控制者复制一次。普通投掷、反射和预警继续各用原入口。
    pub fn receive_wisp_light<'a>(
        &mut self,
        sender: u16,
        owner: [u16; 2],
        body: &[u8],
        now: i32,
        players: impl Iterator<Item = &'a PlayerCharacter>,
        objects: Option<&ObjectWorld>,
    ) -> Result<Option<bool>> {
        let Some(i) = self
            .monsters
            .iter()
            .position(|m| m.identity() == owner && m.is_wisp())
        else {
            return Ok(None);
        };
        let m = &self.monsters[i];
        let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender)) else {
            return Ok(Some(false));
        };
        if sender == self.roster.local
            || m.native.wisp_light_used
            || m.master() != Some(sender)
            || !m.active()
            || m.acknowledged
            || m.hp <= 0
        {
            return Ok(Some(false));
        }
        let Ok(p) = Packet::decode_scaled_particle(body, m.light_scale()) else {
            return Ok(Some(false));
        };
        if p.owner != owner
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || p.secondary != [u16::MAX, 0]
            || !p.data.is_empty()
        {
            return Ok(Some(false));
        }
        // 944E4A..94505D 不重复运行 828090。各席之间的 15h 可交错，不能要求原施法者先发到本席。
        let mut shot = objects
            .into_iter()
            .chain(self.monsters.iter().map(|m| &m.objects))
            .find_map(|world| world.light_motion(&p));
        if shot.is_none() {
            for player in players
                .map(|v| v as &PlayerCharacter)
                .chain(self.apcs.iter().map(|a| &a.player))
            {
                shot = player.copied_light(&p)?;
                if shot.is_some() {
                    break;
                }
            }
        }
        let Some(shot) = shot else {
            return Ok(Some(false));
        };
        self.monsters[i].install_light(&shot, &p, now, true)?;
        Ok(Some(true))
    }
}
