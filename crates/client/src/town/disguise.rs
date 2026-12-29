//! 4B3037…4B3353 只给城镇虚拟角色换主体。装备、技能、移动和碰撞仍属于原角色。
use super::{Assets, TownScene};
use crate::appearance::AppearanceMotion;
use anyhow::{Context, Result};
use dnf_protocol::town::Disguise;
use dnf_pvf::{
    npc::Npc,
    summon::{Kind, SummonDocument},
};

pub(super) struct Costume {
    pub target: Disguise,
    pub motions: [AppearanceMotion; 2],
}

impl Costume {
    /// 4A4BA0 取 NPC 场景动画；514DF0、514BB0 只取 MOB 主动画，不运行怪物 AI。
    pub(super) fn load(assets: &mut Assets, target: Disguise) -> Result<Option<Self>> {
        let (idle, moving) = match target {
            Disguise::None => return Ok(None),
            Disguise::Npc(id) => {
                let npc = Npc::load(&assets.pvf, id.into())?;
                (npc.animation, None)
            }
            Disguise::Monster(id) => {
                let mob = SummonDocument::load(&assets.pvf, Kind::Monster, id.into())?;
                let moving = mob.moving_animation(&assets.pvf)?;
                (mob.waiting, Some(moving))
            }
        };
        assets.mount("town-disguise-resources.json")?;
        let clip = assets.animation(&idle)?;
        let height = clip
            .frames
            .first()
            .context("empty disguise animation")?
            .bounds(assets, 1.)?
            .top;
        let body = |path| {
            let mut motion = AppearanceMotion::independent(&[path]);
            motion.caption_height = height;
            motion
        };
        let rest = body(idle);
        let walk = moving.map(body).unwrap_or_else(|| rest.clone());
        Ok(Some(Self {
            target,
            motions: [rest, walk],
        }))
    }
}

impl TownScene {
    /// 当前已绑定的主体来自身份通知，回放等待它生效后才取帧。
    pub(crate) fn disguise(&self) -> Disguise {
        self.effects
            .costume
            .as_ref()
            .map_or(Disguise::None, |c| c.target)
    }

    /// 58A1F2 已经变身时禁止再次使用。判断不依赖背包当前页和职业。
    pub(crate) fn disguised(&self) -> bool {
        self.effects.costume.is_some()
    }

    /// 4B1B50 在本机使用成功后启动，跨街道使用会话时钟，不能让重复身份延长时间。
    pub(crate) fn start_disguise_timer(&mut self, session_ms: u64, seconds: u32) {
        self.disguise_until = Some(session_ms + 1000 * u64::from(seconds));
    }

    /// 4B2F4A、4B3265 仅由本人提交 E1。键盘、触屏摇杆和点击移动共用两轴状态。
    pub(crate) fn cancel_disguise(
        &mut self,
        assets: &mut Assets,
        now: u64,
        session_ms: u64,
    ) -> Result<bool> {
        let Some(costume) = &self.effects.costume else {
            return Ok(false);
        };
        if self.disguise_until.is_some_and(|end| session_ms >= end)
            || (matches!(costume.target, Disguise::Npc(_)) && self.motion.moving)
        {
            self.disguise_until = None;
            return self.effects.set_disguise(assets, Disguise::None, now);
        }
        Ok(false)
    }
}

/// 逐个读取原版物品。覆盖初见其他玩家、同一身份重发、转向和跨区域后计时。
#[cfg(all(test, not(mobile_platform)))]
#[test]
fn town_disguise() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use dnf_game::character::movement::MovementDirection;
    use dnf_protocol::{
        Character, Frame, USERINFO,
        player::CurrentCharacterInfo,
        town::{AreaState, USER_AREA},
    };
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
    let mut font = Font::new(assets.font()?)?;
    super::mobile::configure_desktop();
    let mut canvas = Canvas::desktop()?;
    let entry = AreaState {
        actor_id: 1,
        town: 1,
        area: 0,
        position: [785, 158],
        direction: 5,
    };
    let actor = Character {
        slot: 0,
        name: "剑士".into(),
        job: 0,
        growth: 0,
        level: 48,
        pvp_grade: 0,
        appearance: dnf_protocol::default_appearance(0)?,
    };
    let mut town = TownScene::enter(&mut assets, entry.clone())?;
    town.prepare_player(&mut assets, &actor)?;
    let catalog = assets.equipment()?;
    let mut counts = [0, 0];
    for item in catalog.1.stackables.values().filter_map(|stk| stk.disguise) {
        let target = dnf_game::inventory::disguise_target(item);
        let notify = |actor_id, appearance| -> Result<Frame> {
            Ok(Frame {
                kind: 0,
                opcode: USERINFO,
                body: CurrentCharacterInfo::town_body(
                    actor_id,
                    &actor,
                    &actor.appearance,
                    100,
                    0,
                    (0, 0),
                    appearance,
                )?,
            })
        };
        let frame = notify(1, target)?;
        town.start_disguise_timer(20, item.seconds);
        town.receive(&mut assets, &frame, 0)?;
        town.receive(&mut assets, &frame, 0)?;
        town.receive(&mut assets, &notify(2, target)?, 0)?;
        if town.players.is_empty() {
            let other = AreaState {
                actor_id: 2,
                position: [685, 158],
                ..entry.clone()
            };
            town.receive(
                &mut assets,
                &Frame {
                    kind: 0,
                    opcode: USER_AREA,
                    body: other.body(),
                },
                0,
            )?;
        }
        assert_eq!(town.disguise(), target);
        assert_eq!(
            town.players[&2].effects.costume.as_ref().unwrap().target,
            target
        );
        counts[usize::from(!item.npc)] += 1;
        let mut plays = 0;
        for moving in [false, true] {
            if item.npc && moving {
                continue;
            }
            town.motion.moving = moving;
            town.players.get_mut(&2).unwrap().motion.moving = moving;
            for facing in [MovementDirection::Left, MovementDirection::Right] {
                town.motion.facing = facing;
                let mut scene = town.scene_with_character(&mut assets, &mut font, &actor)?;
                assert_eq!(scene.town_bodies.len(), 2);
                assert!(scene.town_bodies.iter().all(|b| b.end == b.first + 1));
                town.advance_players(&mut scene)?;
                plays += scene
                    .audio
                    .drain()
                    .iter()
                    .filter(|cmd| {
                        matches!(cmd,
                    crate::audio::Command::Play { tag, .. } if tag == "HWANSU_OUT")
                    })
                    .count();
                scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            }
        }
        assert_eq!(plays, 2);
        town.motion.moving = false;
        assert!(!town.cancel_disguise(&mut assets, 0, 300019)?);
        town.motion.moving = true;
        assert_eq!(town.cancel_disguise(&mut assets, 0, 300019)?, item.npc);
        if !item.npc {
            town.change_area(&mut assets, entry.clone())?;
            assert_eq!(town.disguise(), target);
            assert!(town.cancel_disguise(&mut assets, 0, 300020)?);
        }
        assert_eq!(town.disguise(), Disguise::None);
        assert!(!town.cancel_disguise(&mut assets, 0, 300021)?);
        town.motion.moving = false;
        if let Some(other) = town.players.get(&2) {
            assert_eq!(other.effects.costume.as_ref().unwrap().target, target);
            town.receive(&mut assets, &notify(2, Disguise::None)?, 0)?;
            assert!(town.players[&2].effects.costume.is_none());
        }
    }
    assert_eq!(counts, [5, 13]);
    Ok(())
}
