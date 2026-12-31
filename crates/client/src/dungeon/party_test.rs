impl DungeonScene {
    /// 不持有本机角色的双席回放仍经过频道的全部穿戴与重验入口。
    pub(crate) fn member_equipment(
        &mut self,
        assets: &mut Assets,
        details: dnf_protocol::player::CharacterDetails,
    ) -> Result<bool> {
        self.member_equipment_in_scene(assets, details, None)
    }

    /// 双进程测试只预置同一落石父对象。其行为、销毁、子对象都走正式收发。
    pub(crate) fn fixture_object(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        send: bool,
    ) -> Result<()> {
        let (actor, seat) = if send {
            (local, self.local_seat.context("missing seat")?)
        } else {
            let member = self.others.first_mut().context("missing member")?;
            (&mut member.active, member.seat)
        };
        let r = &actor.player.runtime;
        let [x, y, _] = r.position();
        actor.player.objects.create_stationary(
            dnf_game::passive_object::ObjectDefinition::load(pvf, 8854)?.into(),
            [x, y, 3],
            true,
            4,
            r.resources.now_ms,
            (passive_network(seat), Some(5)),
        )?;
        Ok(())
    }

    /// 回放只记录真正提交和通过接收校验的 MAP 状态 3 与子对象，避免取样时短命对象已消失。
    fn device_event(message: &PeerMessage) -> Option<(u16, u16)> {
        match message.opcode {
            SET_STATE => {
                let p = SetStatePacket::decode_body(&message.body).ok()?;
                (p.network_id == MAP_OBJECT_NETWORK && p.state == 3).then_some((p.object_id, 0))
            }
            CREATE_PASSIVE_OBJECT => {
                let p = PassiveObjectHeader::decode(&message.body).ok()?;
                let [MAP_OBJECT_NETWORK, row] = p.owner? else {
                    return None;
                };
                Some((row, p.index))
            }
            _ => None,
        }
    }
}

impl DungeonScene {
    /// 只记录本次发布中新出现的设备通知。
    fn record_outgoing_devices(&mut self, first: usize) {
        self.device_events.extend(self.outgoing[first..].iter().filter_map(Self::device_event));
    }

    /// 已拒绝或未认领的收件不进入设备事件表。
    fn record_received_device(&mut self, accepted: bool, event: Option<(u16, u16)>) {
        if accepted && let Some(e) = event {
            self.device_events.insert(e);
        }
    }

    /// 核对回放要求的控制对象和装置行数。
    fn matches_fixture(&self, expected: &serde_json::Value) -> bool {
        if let Some(index) = expected["controlled_monster"].as_u64()
            && !self.combat.battle.monsters.iter().any(|m| {
                u64::from(m.info.monster_index) == index
                    && m.master() == Some(self.combat.battle.local_actor())
            })
        {
            return false;
        }
        if let Some(count) = expected["device_rows"].as_u64()
            && self
                .device_events
                .iter()
                .map(|e| e.0)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                < count as usize
        {
            return false;
        }
        true
    }
}
