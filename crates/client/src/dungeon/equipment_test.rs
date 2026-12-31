impl DungeonScene {
    /// 只注入同一时刻的攻击成功事件。保留穿戴、概率、冷却、耐久请求和频道回执的正式路径。
    pub(crate) fn fixture_weapon_wear(
        &mut self,
        local: &mut ActiveCharacter,
        assets: &Assets,
    ) -> Result<()> {
        let now = local.player.runtime.resources.now_ms;
        for _ in 0..1024 {
            self.event(
                local,
                &assets.pvf,
                EquipmentEvent::AttackSuccess,
                Default::default(),
                now,
            )?;
        }
        ensure!(
            local
                .player
                .runtime
                .resources
                .statuses
                .durability_requests
                .as_slice()
                == [9],
            "expected exactly one weapon durability request"
        );
        Ok(())
    }

    /// 只在测试端提供受击或命中事件。真实穿戴、概率、冷却、创建和发送仍由正式代码决定。
    pub(crate) fn fixture_summon_hit(&mut self, local: &mut ActiveCharacter, pvf: &dnf_pvf::Archive,
        attack: bool, count: usize) -> Result<()> {
        let now = local.player.runtime.resources.now_ms;
        let target = self.combat.battle.monsters.first().context("missing test attacker")?.identity();
        let before = self.summons.0.len();
        let event = if attack { EquipmentEvent::AttackSuccess } else { EquipmentEvent::Hit };
        for _ in 0..2048 {
            self.event(local, pvf, event, EventContext { target: Some(target), damage_known: attack, ..Default::default() }, now)?;
            if self.summons.0.len().saturating_sub(before) >= count { return Ok(()); }
        }
        anyhow::bail!("no summon after test hits")
    }

    /// 双端从同一 EQU 取运动声明。仅在测试程序中复制为同一事件的两条必触发条件。
    pub(crate) fn fixture_equipment(
        &mut self,
        local: &mut ActiveCharacter,
        assets: &Assets,
        send: bool,
    ) -> Result<()> {
        use dnf_pvf::equipment::{EquipmentCondition, EquipmentTest};
        let item = 33656;
        let equ = assets.equipped_catalog()?.get(item)?;
        let object = equ
            .parameters
            .as_ref()
            .context("missing test EQU")?
            .ability
            .conditions
            .iter()
            .flat_map(|c| &c.effects)
            .find_map(|effect| match effect {
                Effect::PassiveObject(list) => list.iter().find(|o| o.index == 30065),
                _ => None,
            })
            .context("missing Redrock")?;
        let condition = EquipmentCondition {
            tests: vec![EquipmentTest::EventAttackSuccess(1)],
            effects: vec![
                Effect::Target("myself".into(), None),
                Effect::PassiveObject(vec![object.clone()]),
            ],
        };
        let actor = if send {
            &mut *local
        } else {
            &mut self.others.first_mut().context("missing test peer")?.active
        };
        actor.effects.install(&[EffectSource {
            enchant: None,
            item,
            slot: equ.slot,
            set: None,
            aura: None,
            conditions: vec![condition; 2],
        }]);
        if send {
            self.event(
                local,
                &assets.pvf,
                EquipmentEvent::EventAttackSuccess,
                Default::default(),
                local.player.runtime.resources.now_ms,
            )?;
        }
        Ok(())
    }
}
