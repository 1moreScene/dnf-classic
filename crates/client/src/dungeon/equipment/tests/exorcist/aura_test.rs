//! 斗志散发的 1Ah 只挂给发包角色。用两套洛兰场景和本机 UDP 对照状态栏与实际属性。
use super::*;
use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, SkillEffectPacket};
use dnf_pvf::ui::Parameters;

/// 核对真实斗志槽的原图、触控避让、底栏状态来源及当帧绘制结果。
fn aura_frame(
    room: &DungeonScene,
    actor: &ActiveCharacter,
    a: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
    expected: i32,
) -> Result<()> {
    let mut scene = room.scene(a, font, actor)?;
    if a.touch_controls {
        crate::touch_pad::Pad::default().reserve_status_space(&mut scene);
        scene.draw_touch_counted_gauges(a, [180, 409, 280, 52])?;
    }
    for (id, sheet) in [
        ("counted-icon-0", "icon"),
        ("counted-gauge-0-0", "redgauge"),
    ] {
        let index = scene.find(id)?;
        let Parameters::Image(image) = scene.parameters(index)? else {
            anyhow::bail!("斗志表盘缺少图像")
        };
        assert_eq!(
            image.sprite.path,
            format!("character/common/customui/{sheet}.img")
        );
        if sheet == "icon" {
            assert_eq!(image.sprite.frame, expected);
            if a.touch_controls {
                let [x, y] = scene.states[index.index()].position;
                assert!(scene.touch_clear_of_controls([x, y, 30, 30]));
            }
        }
    }
    if expected == 0x1a {
        if a.touch_controls {
            let mut frames = scene
                .touch_statuses
                .iter()
                .map(|s| s.icon_frame())
                .collect::<Vec<_>>();
            frames.sort_unstable();
            assert_eq!(frames, [1, 2]);
        } else {
            for i in 0..2 {
                let Parameters::Image(image) =
                    scene.parameters(scene.find(&format!("hud:status:{i}:moving"))?)?
                else {
                    anyhow::bail!("斗志散发未绘制能力图标")
                };
                assert_eq!(image.sprite.frame, i + 1);
            }
        }
    }
    scene.render(a, font, canvas)?;
    Ok(())
}

/// 霸体经角色受击类别覆盖入口注入，其余流程从角色时钟开始，经 NUDP 重传到受体和状态消费者。
#[test]
fn exorcist_fighting_aura_udp() -> Result<()> {
    let mut a = exorcist_assets()?;
    a.mount("counted-gauge-resources.json")?;
    a.mount("active-status-hud-resources.json")?;
    a.load_chinese_numbered_strings()?;
    let mut font = Font::new(a.font()?)?;
    for mobile in [false, true] {
        a.touch_controls = mobile;
        let mut canvas = if mobile {
            crate::town::mobile::configure(2400, 1080);
            Canvas::mobile()?
        } else {
            Canvas::desktop()?
        };
        assert_eq!(
            (canvas.width, canvas.height),
            (if mobile { 1067 } else { 854 }, 480)
        );
        let load = |a: &Assets, seat| -> Result<(Character, CharacterDetails)> {
            let (c, mut d) = exorcist(a, seat, if mobile { 0 } else { 35900 })?;
            if seat == 9 {
                d.skills = vec![[67, 1], [89, 3]];
            }
            Ok((c, d))
        };
        let (mut source, mut owner) = party_with_loadout(&mut a, 9, 1, load)?;
        let (mut peer, mut other) = party_with_loadout(&mut a, 10, 1, load)?;
        let role = load(&a, 9)?.0;
        source.view = ActorView::prepare(&mut a, &mut owner.player, role)?;
        for character in [
            &mut owner,
            &mut peer.others[0].active,
            &mut other,
            &mut source.others[0].active,
        ] {
            character.player.update(110, &Default::default(), None)?;
            character.player.apply_local_notifications()?;
        }
        source.update_auras(&mut owner, &a.pvf, 110)?;
        peer.update_auras(&mut other, &a.pvf, 110)?;
        let initial = owner.player.runtime.attributes.primary_stats()?;
        let skill = &owner.player.runtime.skills.skills[&89];
        let gain = skill.static_data(0, None);
        let duration = skill.static_data(2, None);
        let values = [0, 1].map(|k| skill.level_data(k, skill.level, None));
        assert!(gain > 0);
        let now = 110 + 100000 / gain + 1;
        aura_frame(&source, &owner, &mut a, &mut font, &mut canvas, 0x1b)?;
        let p = &mut owner.player;
        p.runtime
            .resources
            .motions
            .set_damage_type_override(Some(1), 110)?;
        p.update(now, &Default::default(), None)?;
        let mut out = vec![];
        p.apply_notifications(Some(&mut out))?;
        p.apply_notifications(Some(&mut out))?;
        let mut packets = 0;
        other.player.runtime.resources.now_ms = now;
        let remote = &mut peer.others[0].active.player;
        remote.update(now, &Default::default(), None)?;
        assert!(!remote.runtime.common_skills.active(89));
        for msg in priest_common::udp(out)? {
            if msg.opcode != CHANGE_SKILL_EFFECT {
                continue;
            }
            let packet = SkillEffectPacket::<0>::decode_body(&msg.body)?;
            assert_eq!(packet.skill, 89);
            assert_eq!(Some(packet.identity), p.runtime.network_identity);
            assert!(peer.receive(9, msg.clone(), &mut other, &a.pvf)?);
            assert!(!peer.receive(9, msg, &mut other, &a.pvf)?);
            packets += 1;
        }
        assert_eq!(packets, 1);
        source.update_auras(&mut owner, &a.pvf, now)?;
        peer.update_auras(&mut other, &a.pvf, now)?;
        for caster in [&owner, &peer.others[0].active] {
            let r = &caster.player.runtime;
            let status = r
                .status_changes(now)
                .filter(|(_, _, id)| *id == Some(89))
                .map(|(v, left, _)| (v.kind, v.value as i32, left))
                .collect::<Vec<_>>();
            assert_eq!(
                status,
                [
                    (0, values[0], Some(duration)),
                    (1, values[1], Some(duration))
                ]
            );
            let current = r.attributes.primary_stats()?;
            assert_eq!([current[0] - initial[0], current[1] - initial[1]], values);
        }
        for ally in [&other, &source.others[0].active] {
            assert!(!ally.player.runtime.common_skills.active(89));
        }
        aura_frame(&source, &owner, &mut a, &mut font, &mut canvas, 0x1a)?;
        owner
            .player
            .runtime
            .resources
            .motions
            .set_damage_type_override(None, now)?;
        for caster in [&mut owner, &mut peer.others[0].active] {
            caster
                .player
                .update(now + duration + 1, &Default::default(), None)?;
            assert!(!caster.player.runtime.common_skills.active(89));
        }
    }
    Ok(())
}
