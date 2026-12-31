//! 两套洛兰战斗场景由真实本机 UDP 传递意念驱动。复用队伍的进场、接收和重复交付检查。
#[path = "monk_driver/technical_test.rs"]
mod technical;
use super::*;
use crate::touch_pad::Support;
use dnf_game::input::BindingInputContext;
use dnf_protocol::peer::{
    CHANGE_SKILL_EFFECT, CREATE_PASSIVE_OBJECT, SkillEffectPacket, StationaryObjectPacket,
};

/// 空手和五种武器先后短按插地、重插，最后按住回收。两个端点都按实际受体检查图标来源。
#[test]
fn monk_driver_udp() -> Result<()> {
    let mut a = super::monk_apparition::assets()?;
    a.touch_controls = true;
    crate::town::mobile::configure(20, 9);
    a.load_chinese_numbered_strings()?;
    crate::game_ui::GameUi::mount(&mut a)?;
    let mut font = Font::new(a.font()?)?;
    // 从同一位未组队的鬼剑士读取独立基值，避免把泄漏过来的 14 误当成队友的初始移速。
    let (ally, details) = loadout(&a, 10)?;
    let ally_initial = ActiveCharacter::from_assets(&mut a, &ally, &details, false, 0)?
        .player
        .runtime
        .attributes
        .get("[move speed]")?;
    for (weapon, kind) in [
        (0, 0),
        (35001, 0),
        (35300, 1),
        (35600, 2),
        (35900, 3),
        (36200, 4),
    ] {
        let (c, d) = technical::loadout(&a, weapon, 0)?;
        let initial = ActiveCharacter::from_assets(&mut a, &c, &d, false, 0)?
            .player
            .runtime
            .attributes
            .get("[move speed]")?;
        let [(mut source, mut owner), (mut peer, mut teammate)] =
            super::monk_apparition::pair(&mut a, weapon, &[[14, 10]])?;
        let mut touch = Support::default();
        let mut keys = BindingInputContext::default();
        let mut phases = Vec::new();
        let mut decisions = Vec::new();
        let p = &mut owner.player;
        p.runtime.skill_input.entries.fill(None);
        p.runtime.skill_input.entries[dnf_protocol::skill::QUICK_SLOTS[0] as usize] = Some(13);
        let s = &p.runtime.skills.skills[&13];
        let amount = s.level_data(kind, s.level, Some(&mut p.skill_environment.modifier)) as f32
            * [0.1, 1., 1., 1., -0.1][kind as usize];
        let change = [15, 0, 10, 11, 33][kind as usize];
        for base in [100, 12100, 24100] {
            for now in (base + 10..=base + 1400).step_by(10) {
                let p = &mut owner.player;
                let mut out = vec![];
                if base < 24100 {
                    if now == base + 20 {
                        touch.start(p, 13);
                    }
                    touch.frame(p, now, &mut out)?;
                } else {
                    // 前两次由触屏环抬手，最后一次用相同快捷栏的持有位走回收。
                    let b = &mut p.skill_environment.bindings;
                    keys.primary.set_key(b.shortcuts[0], now >= base + 20);
                    let held = b.sample(&mut keys, &mut p.runtime, true);
                    p.update(now, &held, None)?;
                    p.apply_notifications(Some(&mut out))?;
                }
                p.objects.publish_creations(0, &mut out)?;
                peer.others[0]
                    .active
                    .player
                    .update(now, &Default::default(), None)?;
                teammate.player.runtime.resources.now_ms = now;
                if !out.is_empty() {
                    for event in priest_common::udp(out)? {
                        let code = event.opcode;
                        match code {
                            CREATE_PASSIVE_OBJECT => {
                                let obj = StationaryObjectPacket::<6>::decode_body(&event.body)?;
                                assert_eq!(obj.owner, p.runtime.network_identity);
                                assert_eq!((obj.index, i32::from(obj.data[1])), (24002, kind));
                                phases.push(obj.data[0]);
                            }
                            CHANGE_SKILL_EFFECT => {
                                let effect = SkillEffectPacket::<1>::decode_body(&event.body)?;
                                assert_eq!(effect.skill, 13);
                                decisions.push(effect.data[0]);
                            }
                            _ => {}
                        }
                        assert!(
                            peer.receive(9, event, &mut teammate, &a.pvf)?,
                            "{weapon} {now} {code:x}"
                        );
                    }
                }
                let remote = &peer.others[0].active.player.runtime;
                assert_eq!(
                    !p.runtime.resources.motions.isCarryWeapon(), !remote.resources.motions.isCarryWeapon(),
                    "{weapon} {now}"
                );
            }
            let now = base + 1400;
            for (room, local) in [(&mut source, &mut owner), (&mut peer, &mut teammate)] {
                room.update_auras(local, &a.pvf, now)?;
                // 本人与异职业队友都经各自的状态栏提交。回收时允许已有图标播放退出过渡。
                if base < 24100 {
                    let scene = room.scene(&mut a, &mut font, local)?;
                    let icons = scene
                        .touch_statuses
                        .iter()
                        .map(|s| s.icon_frame())
                        .collect::<Vec<_>>();
                    assert_eq!(
                        icons,
                        [[0x01, 0x01, 0x37, 0x36, 0x6e][kind as usize]],
                        "{weapon} {now} 受体 {}",
                        local.actor_id
                    );
                }
                for target in [&*local, &room.others[0].active] {
                    let field = (base < 24100 && change == 11).then_some(amount);
                    if target.actor_id == 9 {
                        assert_eq!(!target.player.runtime.resources.motions.isCarryWeapon(), base < 24100);
                        technical::driver_speed(target, initial, 10, field)?;
                    } else {
                        assert!(target.player.runtime.resources.motions.isCarryWeapon());
                        technical::driver_speed(target, ally_initial, 0, field)?;
                    }
                    let rows = room
                        .combat
                        .battle
                        .aura_status_changes(target.player.runtime.network_identity, now)
                        .map(|(c, t)| (c.kind, c.value, c.percent, t))
                        .collect::<Vec<_>>();
                    if base < 24100 {
                        assert_eq!(rows, [(change, amount, false, 0)], "{weapon} {now}");
                    } else {
                        assert!(rows.is_empty(), "{weapon} {rows:?}");
                    }
                }
            }
            // 插地后在两席直接处理装备详情。到下次扫描前不能丢失 13 本人离手、外部光环或重挂的 14。
            if base == 100 {
                let (c, mut outfit) = technical::loadout(&a, weapon, 10)?;
                outfit.equipment.push(technical::coat());
                let field = (change == 11).then_some(amount);
                for level in [11, 10] {
                    for target in [&mut owner, &mut peer.others[0].active] {
                        target.install_details(&a.pvf, &c, &outfit, true)?;
                        assert!(!target.player.runtime.resources.motions.isCarryWeapon());
                        technical::driver_speed(target, initial, level, field)?;
                    }
                    technical::driver_speed(&teammate, ally_initial, 0, field)?;
                    outfit.equipment.pop();
                }
            }
        }
        assert_eq!(phases, [0, 1]);
        assert_eq!(decisions, [0, 1]);
    }
    Ok(())
}
