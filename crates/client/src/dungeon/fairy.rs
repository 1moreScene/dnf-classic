//! 636370 在吸收方所在队伍内分发，0x13 仅携带接触双方身份，效果取本地 OBJ。
use super::*;
use dnf_game::{
    action::Kind,
    dungeon::battle::Battle,
    passive_object::{PassiveObject, fairy::Effect},
};
use dnf_protocol::peer::{HitPacket, ObjectMessage};

/// 51CC50 按场内实例定位。创建者所属容器不决定拾取资格，创建者离场后仍能拾取。
fn dungeon_fairies<'a>(
    players: impl Iterator<Item = &'a mut PassiveObject>,
    world: &'a mut MapScene,
    battle: &'a mut Battle,
) -> impl Iterator<Item = &'a mut PassiveObject> {
    players
        .chain(world.traps.iter_mut().flat_map(|t| &mut t.world.instances))
        .chain(
            battle
                .monsters
                .iter_mut()
                .flat_map(|m| &mut m.objects.instances),
        )
        .chain(
            battle
                .apcs
                .iter_mut()
                .flat_map(|a| &mut a.player.objects.instances),
        )
        .filter(|o| o.fairy().is_some())
}

impl DungeonScene {
    /// 6360E0 按原 OBJ 槽解析表号和字面文本，539A70 使用普通发言底图。
    pub(super) fn draw_object_hint(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut crate::font::Font,
        owner: u16,
        object: &dnf_game::passive_object::PassiveObject,
    ) -> Result<()> {
        let Some(message) = object.speech().or_else(|| object.fairy_hint()) else {
            return Ok(());
        };
        let translated;
        let text = if message.starts_with('<') {
            let reference = dnf_pvf::character::TextValue::reference(message)?;
            translated = assets.script_text(&reference)?;
            &translated
        } else {
            message
        };
        let scale = object.fairy().map_or(1., |f| f.scale());
        let height = assets
            .animation(object.animation_path())?
            .frames
            .first()
            .context("missing balloon anchor")?
            .bounds(assets, scale)?
            .top;
        let [x, y] = self.world.screen_position(object.position(), Layer::Normal);
        crate::game_ui::MessageBalloon::draw_text(
            scene,
            assets,
            font,
            &format!("fairy:{owner}:{}", object.local_identity()[1]),
            text,
            [x, y - height],
        )
    }

    /// 51D914 由受体控制席判交。精灵控制席只负责 17，不替远端角色报告接触。
    pub(super) fn attack_fairies(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        let now = local.player.runtime.resources.now_ms;
        let seat = self.local_seat.unwrap_or_default();
        let mut pickups = Vec::new();
        // 目标也可能是创建者。暂时借出它的实例表，失败时也要归还。
        let mut objects = std::mem::take(&mut local.player.objects.instances);
        let result = (|| -> Result<()> {
            let sources = objects.iter_mut().chain(
                self.others
                    .iter_mut()
                    .flat_map(|m| &mut m.active.player.objects.instances),
            );
            for o in dungeon_fairies(sources, &mut self.world, &mut self.combat.battle) {
                if o.dead || !o.attack_enabled || o.attack.is_none() {
                    continue;
                }
                if let Some(packet) = super::field_hit::field_packet(
                    o,
                    &mut local.player,
                    None,
                    self.last_object_hit,
                    &mut self.last_object_stuck,
                    now,
                )? && let Some((group, effect)) =
                    o.claim_fairy(Kind::Character(seat), &local.effects, now)?
                {
                    pickups.push((packet, group, effect));
                }
            }
            Ok(())
        })();
        local.player.objects.instances = objects;
        result?;
        for (packet, group, effect) in pickups {
            if !self.others.is_empty() {
                self.outgoing
                    .push(ObjectMessage::Hit(packet.clone()).message()?);
            }
            self.grant_fairy(local, pvf, &packet, group, effect)?;
        }
        Ok(())
    }

    /// 944736 以 13 的受体校验发送席。发送者可以拾取另一席创建的精灵，不能替别人拾取。
    pub(super) fn receive_fairy_hit(
        &mut self,
        local: &mut ActiveCharacter,
        index: usize,
        packet: &HitPacket,
        pvf: &dnf_pvf::Archive,
    ) -> Result<Option<bool>> {
        let now = local.player.runtime.resources.now_ms;
        let (before, rest) = self.others.split_at_mut(index);
        let (sender, after) = rest.split_first_mut().context("missing fairy recipient")?;
        let target = &mut sender.active;
        let sources = local
            .player
            .objects
            .instances
            .iter_mut()
            .chain(target.player.objects.instances.iter_mut())
            .chain(
                before
                    .iter_mut()
                    .chain(after)
                    .flat_map(|m| &mut m.active.player.objects.instances),
            );
        let Some(o) = dungeon_fairies(sources, &mut self.world, &mut self.combat.battle)
            .find(|o| o.network_identity() == Some(packet.attacker))
        else {
            return Ok(None);
        };
        if !f32::from_bits(packet.contact_x_bits).is_finite()
            || target.player.runtime.network_identity != Some(packet.target)
            || target.player.runtime.hp.dead
        {
            return Ok(Some(false));
        }
        let Some((group, effect)) =
            o.claim_fairy(Kind::Character(sender.seat), &target.effects, now)?
        else {
            return Ok(Some(false));
        };
        self.grant_fairy(local, pvf, packet, group, effect)?;
        Ok(Some(true))
    }

    /// 恢复在吸收时裁剪一次，后续交给现有恢复队列。祝福和加速直接用异常等级表。
    pub(super) fn grant_fairy(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        p: &HitPacket,
        group: bool,
        effect: Effect,
    ) -> Result<()> {
        let now = local.player.runtime.resources.now_ms;
        let recipient_team = self
            .pvp
            .as_ref()
            .map(|pvp| pvp.team(p.target[1]))
            .transpose()?;
        for a in std::iter::once(&mut *local).chain(self.others.iter_mut().map(|m| &mut m.active)) {
            let r = &mut a.player.runtime;
            if self.pvp.as_ref().is_some_and(|pvp| {
                !pvp.live(a.actor_id) || pvp.team(a.actor_id).ok() != recipient_team
            }) {
                continue;
            }
            if r.hp.dead || (!group && r.network_identity != Some(p.target)) {
                continue;
            }
            effect.apply(
                &mut a.player,
                &mut a.effects,
                p.attacker,
                &a.rules,
                pvf,
                now,
            )?;
        }
        if group {
            // 地下城沿用角色阵营，决斗场由房间分组。APC 只能接受同队分发。
            let team =
                recipient_team.unwrap_or_else(|| local.player.runtime.pvp_group.unwrap_or(0));
            for a in &mut self.combat.battle.apcs {
                a.receive_group_fairy(&effect, p.attacker, team, &local.rules, pvf, now)?;
            }
        }
        Ok(())
    }
}
