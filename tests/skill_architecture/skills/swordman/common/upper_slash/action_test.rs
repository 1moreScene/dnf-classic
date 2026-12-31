//! 鬼剑士通用上挑的请求、动作子状态和缓存动画。
use super::*;
use dnf_game::jobs::swordman::state::SwordmanState;

/// 普攻重入不可跳过清理。角色确认原 05h，不能拿替换后的普攻号确认。
#[test]
fn upper_slash_replay() -> Result<()> {
    run(Skill::UpperSlash, include_str!("input.json"), |c, rows| {
        let upper = SwordmanAttackState::UpperSlash;
        let cast = rows
            .iter()
            .find(|r| r["sub"] == upper.native_code())
            .context("未进入上挑子状态")?;
        ensure!(cast["state"] == "NormalAttack" && cast["armor"] == 1);
        if matches!(c.stage, Stage::Room | Stage::Action) {
            let code = CharacterState::for_job(SwordmanState::NormalAttackSkill).native_code();
            ensure!(
                cast["input"]["pending"][0] == code
                    && cast["input"]["pending"][1] == json!(upper.arguments(2))
            );
            ensure!(cast["input"]["after"] == "None");
        }
        let last = rows.last().unwrap();
        ensure!(last["sub"] == SwordmanAttackState::Normal.native_code() && last["armor"] == 0);
        ensure!(last["effects"][0][2] == false && last["effects"][1][2] == false);
        if c.events.is_empty() {
            ensure!(rows.iter().any(|r| r["effects"][0][2] == true));
            ensure!(
                rows.iter()
                    .any(|r| r["sub"] == upper.native_code() && r["armor"] == 0)
            );
        }
        Ok(())
    })
}

/// 实际交框后将 STUCK 通知送入受击入口，仍须按顺序经过六次回调，目标 HP 不变。
#[test]
fn upper_slash_stuck() -> Result<()> {
    use dnf_game::{
        collision::intersect_animation_boxes,
        combat::{
            character_hit::receive_attack_hit, damage::DamageRules,
            hit_dispatch::quantize_hit_contact, hit_receive::HitCallback::*,
        },
    };
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let cases: Vec<Case> = serde_json::from_str(include_str!("input.json"))?;
    let c = &cases[0];
    let mut p = c.player(&a, [300, 300, 0], false)?;
    let mut target = c.player(&a, [350, 300, 0], false)?;
    let identity = [OWNER[0], OWNER[1] + 1];
    target.runtime.network_identity = Some(identity);
    let hp = target.runtime.hp.value;
    let mut input = dnf_game::input::BindingInputContext::default();
    for t in (0..=c.end).step_by(c.step) {
        for (key, down) in c.input(t) {
            input.primary.set_key(keyboard_index(key).unwrap(), down);
        }
        let held = p
            .skill_environment
            .bindings
            .sample(&mut input, &mut p.runtime, true);
        p.update(t, &held, None)?;
        p.apply_local_notifications()?;
        target.update(t, &Default::default(), None)?;
        let Some(contact) = intersect_animation_boxes(
            &p.runtime.resources.motions.current_attack_boxes(),
            p.runtime.position(),
            true,
            &target
                .runtime
                .resources
                .motions
                .current_frame()
                .unwrap()
                .damage_boxes,
            target.runtime.position(),
            true,
        ) else {
            continue;
        };
        let (contact_x_bits, contact_remaining) = quantize_hit_contact(contact);
        let hit = HitPacket {
            attacker: OWNER,
            target: identity,
            contact_x_bits,
            contact_remaining,
            stuck: true,
            random_seed: 0,
        };
        let result = receive_attack_hit(&hit, &mut p, &mut target, &DamageRules::load(&a)?, None)?;
        ensure!(
            result.received
                && result.callbacks
                    == [
                        AttackerBefore,
                        TargetBefore,
                        Attacker,
                        Target,
                        AttackerAfter,
                        TargetAfter
                    ]
        );
        ensure!(hp == target.runtime.hp.value);
        return Ok(());
    }
    anyhow::bail!("上挑没有交框")
}
