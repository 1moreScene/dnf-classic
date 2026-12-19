//! 636370 在吸收方所在队伍内分发，0x13 仅携带接触双方身份，效果取本地 OBJ。
use super::*;
use dnf_game::passive_object::fairy::Effect;
use dnf_protocol::peer::{HitPacket, ObjectMessage};
impl DungeonScene {
    /// 6360E0 按原 OBJ 槽解析表号和字面文本，539A70 使用普通发言底图。
    pub(super) fn draw_fairy_hint(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut crate::font::Font,
        owner: u16,
        object: &dnf_game::passive_object::PassiveObject,
        message: &str,
    ) -> Result<()> {
        let translated;
        let text = if message.starts_with('<') {
            let reference = dnf_pvf::character::TextValue::reference(message)?;
            translated = assets.script_text(&reference)?;
            &translated
        } else {
            message
        };
        let scale = object.fairy().context("missing fairy")?.scale();
        let height = assets
            .animation(object.animation_path())?
            .frames
            .first()
            .context("missing fairy body")?
            .bounds(assets, scale)?
            .top;
        let [x, y] = self.world.screen_position(object.position(), Layer::Normal);
        crate::game_ui::MessageBalloon::draw_text(
            scene,
            assets,
            font,
            &format!("fairy:{owner}:{}", object.id),
            text,
            [x, y - height],
        )
    }

    /// 636E40 至 6373E0 由精灵的控制端查本帧碰撞，同一只精灵只接受首个有效角色。
    pub(super) fn attack_fairies(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<()> {
        if !local
            .player
            .objects
            .instances
            .iter()
            .any(|o| o.fairy().is_some() && !o.dead)
        {
            return Ok(());
        }
        let mut objects = std::mem::take(&mut local.player.objects.instances);
        let result = (|| -> Result<()> {
            for o in &mut objects {
                if o.dead || !o.attack_enabled || o.fairy().is_none() || o.attack.is_none() {
                    continue;
                }

                let mut hit = None;
                for a in std::iter::once(&mut *local)
                    .chain(self.others.iter_mut().map(|m| &mut m.active))
                {
                    let Some(contact) = o.character_contact(&a.player.runtime) else {
                        continue;
                    };
                    if let Some(p) = crate::actor_hit::checked_object_hit(
                        None,
                        &mut a.player,
                        o,
                        contact,
                        None,
                        &mut self.last_object_stuck,
                    )? && !p.stuck
                    {
                        hit = Some(p);
                        break;
                    }
                }
                if let Some(p) = hit
                    && let Some(fairy) = o.absorb_fairy(local.player.runtime.resources.now_ms)?
                {
                    if !self.others.is_empty() {
                        self.outgoing.push(ObjectMessage::Hit(p.clone()).message()?);
                    }
                    self.grant_fairy(
                        local,
                        pvf,
                        &p,
                        fairy.group,
                        fairy.effect(&o.definition.document.int_data)?,
                    )?;
                }
            }
            Ok(())
        })();
        local.player.objects.instances = objects;
        result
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
        use dnf_game::character::active_status::ActiveStatusSource;
        let now = local.player.runtime.resources.now_ms;
        for a in std::iter::once(local).chain(self.others.iter_mut().map(|m| &mut m.active)) {
            let r = &mut a.player.runtime;
            if r.hp.dead || (!group && r.network_identity != Some(p.target)) {
                continue;
            }
            match effect {
                Effect::Restore { hp, mp, divisor } => {
                    let max_hp = r.attributes.integer("[hp max]")?;
                    for (enabled, is_hp, current, max) in [
                        (hp, true, r.hp.value, max_hp),
                        (
                            mp,
                            false,
                            a.player.usage.mp.value,
                            a.player.skill_environment.maximum_mp,
                        ),
                    ] {
                        if enabled && current < max {
                            let amount = dnf_pvf::equipment::RecoveryAmount {
                                value: dnf_pvf::equipment::RecoveryValue::Fixed(
                                    (max - current).min(max / divisor),
                                ),
                                duration_ms: 1000,
                            };
                            a.effects.recover(&mut a.player, is_hp, amount, pvf, now)?;
                        }
                    }
                }
                Effect::Buff(key, duration) => {
                    a.effects.buffs.apply(key, now.wrapping_add(duration));
                    a.effects.buffs.sync(&mut a.player, pvf, now)?;
                }
                Effect::Status(kind, level) => {
                    let slot =
                        kind.parameters(&r.resources.statuses.table, level, r.queue.object_flags);
                    let source = ActiveStatusSource {
                        identity: Some(p.attacker),
                        ..Default::default()
                    };
                    r.set_active_status(kind, slot.level, slot.duration, &slot.parameters, source)?;
                }
            }
        }
        Ok(())
    }
}
