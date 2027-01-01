//! 4B412D..4B41D2 把 CHR 的首项装入 +220，后续项按声明顺序挂至首项。
use super::*;
use dnf_pvf::character::{Document as Job, Paths, resolve_path};

pub(super) struct GhostMotion {
    job: u8,
    paths: Vec<String>,
}

impl GhostMotion {
    /// 所有职业都从自己的 CHR 引用完整 ANI，不再依装备的 LAY 名称组装。
    fn load(assets: &mut Assets, job: u8) -> Result<Self> {
        let (chr, declaration) = Job::for_job(&assets.pvf, job)?;
        let Some(Paths::List { paths }) = declaration.motions.get("[ghost motion]") else {
            bail!("缺少职业幽灵动作表");
        };
        let mut layers = Vec::new();
        for index in 0..paths.len() {
            if let Some(name) = declaration.motion("[ghost motion]", Some(index))?
                && let Some(path) = resolve_path(&chr, name)?
            {
                layers.push(path);
            }
        }
        ensure!(!layers.is_empty(), "职业幽灵动作为空");
        assets.mount("powerwar-ghost-resources.json")?;
        Ok(Self { job, paths: layers })
    }

    /// 4B2A7E 的动作 -5 替换穿戴层。主层和附层复用地图内角色时钟、镜像及原帧混色。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        prefix: &str,
        pos: [i32; 2],
        left: bool,
    ) -> Result<()> {
        for (i, path) in self.paths.iter().enumerate() {
            let id = scene.add_control(
                Control::new(
                    format!("{prefix}-ghost-{i}"),
                    pos,
                    Parameters::Animation { path: path.clone() },
                )?,
                assets,
            )?;
            scene.use_game_animation(id, assets, left)?;
        }
        Ok(())
    }
}

impl TownScene {
    /// 对照频道通知与本次区域实际身份。先来 3 再来 24、重建场景和同编号换角都能选中正确职业。
    pub(crate) fn sync_ghosts(
        &mut self,
        assets: &mut Assets,
        local: &dnf_protocol::Character,
        actors: &BTreeSet<u16>,
    ) -> Result<()> {
        let local_id = self.entry.actor_id;
        self.ghosts.retain(|id, _| {
            actors.contains(id) && (*id == local_id || self.players.contains_key(id))
        });
        for &actor in actors {
            let job = if actor == local_id {
                local.job
            } else if let Some(user) = self.players.get(&actor) {
                user.character.job
            } else {
                continue;
            };
            if self.ghosts.get(&actor).is_none_or(|v| v.job != job) {
                self.ghosts.insert(actor, GhostMotion::load(assets, job)?);
            }
        }
        Ok(())
    }
}

#[cfg(all(test, not(mobile_platform)))]
mod tests {
    use super::*;
    use crate::canvas::Canvas;
    use dnf_protocol::Character;

    /// 六个 CHR 的两层原 ANI 依次覆盖左右方向、全周期、重建与撤销，统一使用桌面宽屏。
    #[test]
    fn assault_ghost_motion() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        for bundle in [
            "character",
            "appearance",
            "job",
            "town",
            "town-player",
            "town-object",
            "town-area",
        ] {
            assets.mount(&format!("{bundle}-resources.json"))?;
        }
        super::super::mobile::configure_desktop();
        let mut canvas = Canvas::desktop()?;
        let mut font = Font::new(assets.font()?)?;
        let entry = AreaState {
            actor_id: 1,
            town: 1,
            area: 0,
            position: [785, 158],
            direction: 5,
        };
        let mut town = TownScene::enter(&mut assets, entry)?;
        for job in 0..6 {
            let actor = Character {
                slot: 0,
                name: "复活".into(),
                job,
                growth: 0,
                level: 48,
                pvp_grade: 0,
                appearance: dnf_protocol::default_appearance(job)?,
            };
            town.prepare_player(&mut assets, &actor)?;
            town.sync_ghosts(&mut assets, &actor, &BTreeSet::from([1]))?;
            assert_eq!(town.ghosts[&1].paths.len(), 2);
            for facing in [MovementDirection::Left, MovementDirection::Right] {
                town.motion.facing = facing;
                let mut scene = town.scene_with_character(&mut assets, &mut font, &actor)?;
                for i in 0..2 {
                    let id = scene.find(&format!("town-player-ghost-{i}"))?;
                    assert!(scene.has_game_clock(id.index()));
                    assert_eq!(
                        scene.mirrored_animations.contains(&id.index()),
                        facing == MovementDirection::Left
                    );
                }
                for delta in [0, 160, 160, 160, 160] {
                    scene.advance(delta);
                    scene.render_frame(&mut assets, &mut font, &mut canvas)?;
                }
            }
            town.sync_ghosts(&mut assets, &actor, &BTreeSet::new())?;
            let mut scene = town.scene_with_character(&mut assets, &mut font, &actor)?;
            assert!(scene.find("town-player-ghost-0").is_err());
            assert_eq!(scene.town_bodies.len(), 1);
            scene.render_frame(&mut assets, &mut font, &mut canvas)?;
        }
        Ok(())
    }
}
