//! 原封印1050→30500/30501/30503→610，再由实际技能三草人触发感叹号与吞食绘制。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::character::movement::MovementDirection;
use dnf_game::{
    character::{StateRequest, state::CharacterState},
    dungeon::battle::State,
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::{ObjectMessage, SetStatePacket};

/// 通过原槽二和正式召唤调度取得第一只610，保留原对象来源和席位身份。
fn fire_spirit(assets: &mut Assets, right: bool) -> Result<(DungeonScene, ActiveCharacter, i32)> {
    let (mut room, mut active) = noirpera_fire_aura_test::setup(assets, right)?;
    let source = room.combat.battle.monsters[0].identity();
    assert!(room.combat.battle.receive_object(
        11,
        ObjectMessage::State(SetStatePacket {
            network_id: source[0],
            object_id: source[1],
            state: 8,
            arguments: vec![2]
        }),
        &room.world.collision_map
    )?);
    room.combat.battle.install_control(active.actor_id, None, 3);
    for now in (4..15005).step_by(10) {
        active
            .player
            .update(now, &Default::default(), Some(&room.world.collision_map))?;
        room.combat
            .battle
            .update(&mut active.player, &room.world.collision_map, now, &[])?;
        room.combat.battle.resolve_monster_summons(
            &assets.pvf,
            &room.world.collision_map,
            &mut active.player,
            &mut room.combat.deaths.scene,
            now,
        )?;
        if let Some(id) = room
            .combat
            .battle
            .monsters
            .iter()
            .find(|m| m.info.monster_index == 610)
            .map(|m| m.identity())
        {
            room.combat.battle.monsters.retain(|m| m.identity() == id);
            return Ok((room, active, now));
        }
    }
    anyhow::bail!("original Braze meteor/generator did not produce610")
}

/// 同一正式Scene隐藏当前吞食主体或公共感叹号，差分不移除地图和角色，不改变动作时钟。
fn capture(
    room: &DungeonScene,
    active: &ActiveCharacter,
    assets: &mut Assets,
    font: &mut Font,
    out: &std::path::Path,
    right: bool,
    phase: &str,
) -> Result<usize> {
    let mut scene = room.scene(assets, font, active)?;
    let mut full = Canvas::new(640, 480)?;
    scene.render(assets, font, &mut full)?;
    let mut repeated = Canvas::new(640, 480)?;
    scene.render(assets, font, &mut repeated)?;
    assert_eq!(full.pixels, repeated.pixels);
    let mut count = 0;
    for (i, c) in scene.document.controls.iter().enumerate() {
        let path = match c.parameters()? {
            dnf_pvf::ui::Parameters::Animation { path } => path.to_ascii_lowercase(),
            _ => continue,
        };
        if (matches!(phase, "notice" | "end") && path.ends_with("/exclamation.ani"))
            || (matches!(phase, "eat" | "end") && path.ends_with("/eatdecoy.ani"))
        {
            scene.states[i].visible = false;
            count += 1;
        }
    }
    let mut hidden = Canvas::new(640, 480)?;
    scene.render(assets, font, &mut hidden)?;
    let pixels = full
        .pixels
        .iter()
        .zip(&hidden.pixels)
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(count > 0, phase != "end");
    assert_eq!(pixels > 0, phase != "end", "right={right} phase={phase}");
    let path = out.join(format!("{right}-{phase}.png"));
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    full.save(&path)?;
    Ok(pixels)
}

/// 两朝向均从封印实际派生610，再用受击快捷键生产23001，检查通知、吞食与主体退出。
#[test]
fn noirpera_ador_decoy_actual_seal_canvas() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("artifacts/noirpera/render/ador-decoy");
    std::fs::create_dir_all(&out)?;
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let mut rows = vec![];
    for right in [false, true] {
        let (mut room, mut active, start) = fire_spirit(&mut assets, right)?;
        // 召唤实例有自己的初始朝向，不能从布兰兹或草人所在一侧推断。
        room.combat.battle.monsters[0].right = right;
        let pos = room.combat.battle.monsters[0].position();
        let point = [pos[0] + if right { 40 } else { -40 }, pos[1], 0];
        room.world.follow_world([pos[0], pos[1]]);
        let mut p =
            PlayerCharacter::load_job(&assets.pvf, 3, point.map(|v| v as f32), 4, 0, 60, 1)?;
        // 公共怪物 AI 从本机角色取随机时钟，替换角色时沿用房间的固定时钟，防止随机走位改变朝向。
        p.runtime.damage.clock = active.player.runtime.damage.clock;
        p.runtime.network_identity = Some([0x111, active.actor_id]);
        p.install_skills(&assets.pvf, &[[3, 10]])?;
        p.runtime.attributes.set_base("[hp max]", 1_000_000)?;
        p.runtime.assign_hp(1_000_000, true);
        p.usage.mp.value = 1000;
        p.runtime.resources.facing = if right {
            MovementDirection::Left
        } else {
            MovementDirection::Right
        };
        let mut ch = room.view.character.clone();
        ch.job = 3;
        ch.growth = 4;
        ch.appearance.clear();
        room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
        p.update(start, &Default::default(), Some(&room.world.collision_map))?;
        p.receive_state(&StateRequest {
            state: CharacterState::Knockback,
            arguments: vec![4, 100, 0, 0, 1000],
            priority: 3,
            sent: true,
        })?;
        let slot = p
            .runtime
            .skill_input
            .entries
            .iter()
            .position(|s| *s == Some(3))
            .context("Warp binding")?;
        p.runtime.skill_input.entries.swap(slot, 0);
        let mut input = BindingInputContext::default();
        input
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], true);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut input, &mut p.runtime, true);
        p.update(start + 10, &held, Some(&room.world.collision_map))?;
        p.apply_local_notifications()?;
        assert_eq!(
            p.objects
                .instances
                .iter()
                .filter(|o| o.definition.index == 23001)
                .count(),
            1
        );
        p.objects.publish_creations(0, &mut vec![])?;
        active.player = p;
        let mut phases = vec![];
        let mut ate = false;
        for now in (start + 11..start + 6001).step_by(10) {
            active
                .player
                .update(now, &Default::default(), Some(&room.world.collision_map))?;
            room.combat
                .battle
                .update(&mut active.player, &room.world.collision_map, now, &[])?;
            let m = &room.combat.battle.monsters[0];
            let phase = match m.state {
                State::Spirit(17) => Some("notice"),
                State::Spirit(18) if m.animation.frame.is_some_and(|f| f > 0) => Some("eat"),
                // 感叹号属于独立特效，不能把吞食主体回待机的时点当成两者共同结束。
                _ if ate
                    && m.state != State::Spirit(18)
                    && !m
                        .objects
                        .effects
                        .iter()
                        .any(|e| e.path.to_ascii_lowercase().ends_with("/exclamation.ani")) =>
                {
                    Some("end")
                }
                _ => None,
            };
            if let Some(phase) = phase {
                if phases.contains(&phase) {
                    continue;
                }
                if phase != "end" {
                    assert_eq!(m.right, right, "phase={phase}");
                }
                if phase == "eat" {
                    ate = true;
                }
                let pixels = capture(&room, &active, &mut assets, &mut font, &out, right, phase)?;
                rows.push(serde_json::json!({"right":right,"actual_right":m.right,"phase":phase,"now":now,"source":m.identity(),"pixels":pixels}));
                phases.push(phase);
                if phase == "end" {
                    break;
                }
            }
        }
        assert_eq!(
            phases,
            ["notice", "eat", "end"],
            "Noire610 actual Decoy lifecycle right={right}"
        );
    }
    std::fs::write(out.join("frames.json"), serde_json::to_vec_pretty(&rows)?)?;
    Ok(())
}
