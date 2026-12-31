//! 正式角色、伤害结算和宽屏场景的离屏对照。
use crate::{
    action_test::ActionTest, assets::Assets, canvas::Canvas, font::Font, scene::Scene,
    window::Controller,
};
use sha2::{Digest, Sha256};
use std::path::Path;
include!("support/replay_test.rs");
#[path = "at_gunner/at_spitfire/c4/remote_test.rs"]
mod at_c4;
#[path = "at_gunner/common/fast_knee/action_test.rs"]
mod at_fast_knee;
#[path = "gunner/spitfire/c4/remote_test.rs"]
mod c4;
#[path = "gunner/common/fast_knee/action_test.rs"]
mod fast_knee;
#[path = "gunner/mechanic/gaebolg/punch_test.rs"]
mod gaebolg;
#[path = "swordman/common/hard_attack/action_test.rs"]
mod hard_attack;
#[path = "support/melee_test.rs"]
mod melee;
#[path = "fighter/common/single_kick/action_test.rs"]
mod single_kick;
#[path = "swordman/common/upper_slash/action_test.rs"]
mod upper_slash;

struct ContextData(Assets);
impl ContextData {
    /// 所有场景读取同一批资源，每条用例分别创建角色和画布。
    fn new() -> Result<Self> {
        Ok(Self(Assets::open(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"),
        )?))
    }
    /// 只负责带画面的用例，地下城及动作边界由游戏库测试接收。
    fn capture(&mut self, c: &Case) -> Result<Option<Vec<Value>>> {
        match c.stage {
            Stage::Screen | Stage::Character => Ok(Some(screen(&mut self.0, c)?)),
            _ => Ok(None),
        }
    }
}

/// 特效和音频命令必须真正出现，受击回调保持原六段。
fn validate(c: &Case, trace: &[Value]) -> Result<()> {
    if c.stage == Stage::Screen || c.stage == Stage::Character {
        ensure!(trace.iter().any(|r| {
            r["audio"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a.get("Play").is_some())
        }));
        ensure!(trace.iter().any(|r| r["pixels"] != trace[0]["pixels"]));
    }
    if c.stage == Stage::Character {
        use dnf_game::combat::hit_receive::HitCallback::*;
        let target = &trace.last().unwrap()["view"]["target"];
        ensure!(!target["hits"].as_array().unwrap().is_empty());
        ensure!(
            target["callbacks"]
                == json!([
                    AttackerBefore,
                    TargetBefore,
                    Attacker,
                    Target,
                    AttackerAfter,
                    TargetAfter
                ])
        );
    }

    Ok(())
}
/// 不经过系统窗口。控制器按真实物理键、角色和地图推进，逐帧比较整块桌面画布与送交音频的命令。
fn screen(assets: &mut Assets, c: &Case) -> Result<Vec<Value>> {
    let mut canvas = Canvas::desktop()?;
    ensure!([canvas.width, canvas.height] == [854, 480]);
    // 男女枪手共用的 FastKnee 图集由诺伊佩拉 APC 清单持有，沿用正式地下城挂载的同一份 IMG。
    if c.skill == Skill::FastKnee {
        assets.mount("dungeon-noirpera-apc-resources.json")?;
    }
    // 正式副本中的职业动作会引用同一批怪物、APC 和魔法师图集。
    if matches!(c.skill, Skill::Job(_)) {
        for manifest in ["dungeon-noirpera-apc-resources.json", "dungeon-monster-objects-resources.json", "mage-resources.json"] {
            assets.mount(manifest)?;
        }
    }
    let mut flow = ActionTest::load(assets, c.job)?;
    let mut scene = Scene::from_document(
        "",
        dnf_pvf::ui::Document {
            encoding: "",
            controls: vec![],
        },
        assets,
    )?;
    let mut font = Font::new(assets.font()?)?;
    flow.actor = c.player(&assets.pvf, flow.actor.runtime.position(), false)?;
    let mut character = flow.appearance.character.clone();
    character.level = 60;
    character.growth = c.growth;
    flow.appearance =
        crate::action_test::TestAppearance::prepare(assets, &mut flow.actor, character)?;
    if c.stage == Stage::Character {
        assets.load_chinese_numbered_strings()?;
        crate::game_ui::GameUi::mount(assets)?;
        flow.enable_hit_target(assets, 0, true, 0)?;
        let target = &mut flow.hit.as_mut().unwrap().target;
        target.runtime.attributes.set_base("[hp max]", 100000)?;
        target.runtime.assign_hp(100000, true);
        reset_clock(target);
        flow.actor.objects.install_scene([0, 1], false, [].into());
        flow.actor.skill_environment.network_identity = Some([0, 1]);
    }
    let mut trace = vec![];
    for t in (0..=c.end).step_by(c.step) {
        c.interrupt(&mut flow.actor, t)?;
        for (key, down) in c.input(t) {
            ensure!(flow.physical_key_state(key, down) == Some(true));
        }
        if t > 0 {
            scene.advance(c.step as u64);
        }
        if let Some(hit) = &mut flow.hit {
            use dnf_game::action::{Candidate, Key, Kind};
            let r = &mut hit.target.runtime;
            if c.events.contains(&(t, Event::LoseTarget)) {
                r.assign_hp(0, true);
            }
            let mut id = r.network_identity.unwrap();
            if c.events
                .iter()
                .any(|&(time, e)| e == Event::MissingTarget && time <= t)
            {
                id[1] += 1;
            }
            let target = Candidate {
                key: Key::Character(id),
                network: Some(id),
                kind: Kind::Character(0),
                team: Some(1),
                position: r.position(),
                right: false,
                level: 1,
                hp: Some(r.hp.value),
                max: Some(100000),
                mp: None,
                alive: r.hp.value > 0,
                confused: false,
                master: None,
                ai_target: None,
                attack: None,
                velocity: None,
            };
            flow.actor
                .objects
                .install_scene([0, 1], false, [target].into());
        }
        flow.update(&mut scene, assets, &mut font)
            .with_context(|| format!("动作帧 {t}"))?;
        scene.render(&mut *assets, &mut font, &mut canvas)?;
        let mut row = snapshot(c, &mut flow.actor, t);
        row["view"] = flow.snapshot();
        row["keys"] = json!(c.input(t));
        row["audio"] = json!(scene.audio.drain());
        row["pixels"] = json!(format!(
            "{:x}",
            Sha256::digest(bytemuck::cast_slice::<u32, u8>(&canvas.pixels))
        ));
        if let Some(dir) = output()
            && (t == c.end || t % 400 == 0 || t == 200)
        {
            let frames = dir.join("frames").join(&c.name);
            fs::create_dir_all(&frames)?;
            canvas.save(&frames.join(format!("{t}.png")))?;
        }
        trace.push(row);
    }
    Ok(trace)
}

#[path = "phase6/jobs_test.rs"]
mod phase6;
