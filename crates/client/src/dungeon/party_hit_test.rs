impl DungeonScene {
    /// 单元测试以显式接触框模拟允许命中友方的攻击。收发双方使用相同输入，不能由网络提供伤害或 ATK。
    pub(crate) fn fixture_hit(&mut self, local: &mut ActiveCharacter, send: bool) -> Result<()> {
        use dnf_game::{
            attack::AttackInfo, character::active_status::ActiveStatus, collision::CollisionBox,
        };
        let member = self.others.first_mut().context("missing fixture target")?;
        let (source, target) = if send {
            (local, &mut member.active)
        } else {
            (&mut member.active, local)
        };
        let r = &mut source.player.runtime;
        let mut info = AttackInfo {
            attack_friend: true,
            absolute_damage: 9,
            damage_reaction: 0,
            ..Default::default()
        };
        let slot = ActiveStatus::Slow.parameters(
            &r.resources.statuses.table,
            5,
            target.player.runtime.queue.object_flags,
        );
        info.active_status[0] = slot;
        info.active_status[0].probability = 100.;
        r.resources.motions.attack = info;
        if send {
            let contact = CollisionBox {
                origin: target.player.runtime.position().map(|v| v as f32),
                size: [1.; 3],
            };
            let mut clock = r.damage.clock;
            let p = attempt_player_hit(
                &mut source.player,
                &mut target.player,
                None,
                Some(contact),
                [0, 0],
                crate::actor_hit::HitTiming {
                    last_hit: None,
                    last_stuck: &mut member.last_stuck,
                    clock: &mut clock,
                },
            )?
            .context("test dispatch failed")?;
            let result = receive_party_hit(
                &p,
                &mut source.player,
                &mut target.player,
                &source.rules,
                None,
            )?;
            ensure!(
                result.received && result.report.is_none(),
                "remote calculated HP"
            );
            self.impacts.pending.extend(result.effect);
            self.outgoing.push(PeerMessage {
                kind: 2,
                opcode: HIT,
                body: p.encode_body(),
            });
        }
        Ok(())
    }
}
