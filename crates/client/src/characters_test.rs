impl CharacterFlow {
    /// 离线验收与城镇共用的右侧控件，无需登录账号。
    pub(crate) fn test_mobile_title(&self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<()> {
        self.location_title(scene, assets, font)?;
        self.game_ui.build_claim_button(scene, assets, font)
    }
}

/// 仅测试进程接收夹具命令，其他事件继续由正式回放处理。
fn apply_fixture(
    kind: &str,
    command: &serde_json::Value,
    flow: &mut CharacterFlow,
    assets: &mut Assets,
    scene: &mut Scene,
    font: &mut Font,
    advance: &mut impl FnMut(&mut Scene, &mut Assets, u64),
) -> Result<bool> {
    match kind {
        "fixture_weapon_wear" => flow
            .dungeon
            .as_mut()
            .context("test dungeon")?
            .fixture_weapon_wear(flow.active.as_mut().context("test player")?, assets)?,
        "fixture_summon_hit" => flow
            .dungeon
            .as_mut()
            .context("test dungeon")?
            .fixture_summon_hit(flow.active.as_mut().context("test player")?, &assets.pvf,
                command["attack"] == true, command["count"].as_u64().unwrap_or(1) as usize)?,
        "fixture_equipment" => flow
            .dungeon
            .as_mut()
            .context("test dungeon")?
            .fixture_equipment(
                flow.active.as_mut().context("test player")?,
                assets,
                command["send"] == true,
            )?,
        "fixture_object" => flow
            .dungeon
            .as_mut()
            .context("test dungeon")?
            .fixture_object(
                flow.active.as_mut().context("test player")?,
                &assets.pvf,
                command["send"] == true,
            )?,
        "fixture_hit" => flow.dungeon.as_mut().context("test dungeon")?.fixture_hit(
            flow.active.as_mut().context("test player")?,
            command["send"] == true,
        )?,
        "advance_to_monster_object" => {
            let id = command["index"].as_u64().context("monster object")?.try_into()?;
            // 统一推进场景、角色、战斗和网络，避免回放后续事件时局部时钟倒退。
            for _ in 0..1200 {
                advance(scene, assets, 100);
                flow.update(scene, assets, font)?;
                if flow.dungeon.as_ref().context("test room")?.has_monster_object(id) {
                    break;
                }
            }
            ensure!(flow.dungeon.as_ref().context("test room")?.has_monster_object(id), "monster object {id} timed out");
        }
        "fixture_devices" => flow.dungeon.as_mut().context("test dungeon")?.fixture_devices(
            &assets.pvf,flow.active.as_mut().context("test player")?,command["phase"].as_u64().context("device phase")?
        )?,
        "fixture_breakable" => flow.dungeon.as_mut().context("test dungeon")?.fixture_breakable(
            &assets.pvf,flow.active.as_mut().context("test player")?,command["break"].as_bool().unwrap_or_default()
        )?,
        "fixture_apc" => flow.dungeon.as_mut().context("test dungeon")?.fixture_apc(
            assets, flow.maps.as_ref().context("test maps")?,
            command["index"].as_i64().context("test APC")?.try_into()?,
            flow.active.as_ref().context("test player")?.player.runtime.resources.now_ms,
        )?,
        "fixture_pvp_summon" => flow.dungeon.as_mut().context("missing PVP scene")?
            .fixture_pvp_summon(&assets.pvf, flow.active.as_mut().context("missing fighter")?)?,
        "fixture_pvp_last_hp" => {
            // 仅在测试进程下调本机存活角色的 HP。死亡仍须由对手实际命中触发。
            ensure!(flow.dungeon.as_ref().is_some_and(DungeonScene::pvp_started), "PVP not started");
            let actor = &mut flow.active.as_mut().context("missing fighter")?.player.runtime;
            ensure!(actor.controlling && actor.hp.value > 0, "invalid fixture actor");
            actor.request_hp(1, true)?;
        }
        "fixture_status" => status_test::apply(flow, command)?,
        _ => return Ok(false),
    }
    Ok(true)
}
