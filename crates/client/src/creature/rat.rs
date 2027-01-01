//! 88F3F0..890327。CNRatCreature 的点心包、最后一帧的食用动作及头顶图标。
use super::*;
use dnf_pvf::equipment::{Catalog, LotteryRule};

const SUPER: &str = "creature/rat_male/effect/animation/superbuffup.ani";
const ICON: &str = "creature/rat_male/buffitemicon.img";

/// 88F956 的十项跳表。动作下标取 CRE 的 [etc motion]，图标下标取 E81D10 的图集。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Buff {
    item: u32,
    motion: usize,
    icon: i32,
}

impl Buff {
    /// 88FD54..88FD8C 选择 [upgradable legacy]，两端都从当前 PVF 读出候选表。
    fn table(catalog: &Catalog, archive: &dnf_pvf::Archive, species: u32) -> Result<LotteryRule> {
        let id = match species {
            30 => 7323,
            31 => 7324,
            _ => anyhow::bail!("invalid rat species"),
        };
        let rule = LotteryRule::read(catalog, archive, id)?;
        anyhow::ensure!(rule.upgrade, "invalid rat item table");
        Ok(rule)
    }

    /// 88F8E7 在抽数等于本项累计值时仍选择这一项。
    fn decide(
        catalog: &Catalog,
        archive: &dnf_pvf::Archive,
        species: u32,
        draw: u32,
    ) -> Result<Self> {
        let rule = Self::table(catalog, archive, species)?;
        let roll = draw % 100_000;
        let item = rule
            .choices
            .iter()
            .find(|(end, _)| roll <= *end)
            .map_or(rule.default.item, |(_, v)| v.item);
        let (motion, icon) = match item {
            7313 => (0, 2),
            7318 => (0, 3),
            7314 => (1, 4),
            7319 => (2, 6),
            7315 => (3, 7),
            7320 => (3, 8),
            7316 => (4, 0),
            7321 => (4, 1),
            7317 | 7322 => (5, 5),
            _ => anyhow::bail!("unknown rat effect {item}"),
        };
        anyhow::ensure!(catalog.1.stackables.contains_key(&item), "missing rat item");
        Ok(Self { item, motion, icon })
    }

    /// 88F57C 的第 3 项直接返回。其余各项先播放声音，再播放音效。
    fn sounds(&self, species: u32) -> &'static [&'static str] {
        match (self.motion, species) {
            (0, 30) => &["BANGSIL_CHEESE_VO", "BANGSIL_CHEESE"],
            (0, _) => &["MONGSIL_CHEESE_VO", "BANGSIL_CHEESE"],
            (1, _) => &["BANGSIL_BEEF_VO", "BANGSIL_BEEF"],
            (2, _) => &["MONGSIL_PATAL_VO", "MONGSIL_PATAL"],
            (4, 30) => &["BANGSIL_PEPPER_VO", "BANGSIL_PEPPER"],
            (4, _) => &["MONGSIL_PEPPER_VO", "BANGSIL_PEPPER"],
            (5, 30) => &["BANGSIL_SUPER_VO", "BANGSIL_SUPER"],
            (5, _) => &["MONGSIL_SUPER_VO", "BANGSIL_SUPER"],
            _ => &[],
        }
    }
}

/// 点心属于这次施放。图标可以比食用动作晚结束，效果仅由本机主人派发一次。
pub(super) struct Snack {
    buff: Buff,
    started: Option<i32>,
    elapsed: i32,
    effect: Option<CNRDAnimation>,
    pending: Option<u32>,
}

impl Pet {
    /// 登记已核对主人身份和穿戴的 05h。两塔限制背包主动使用，点心直接经 +4A4 发 18h。
    pub(crate) fn expect_snack(&mut self, tier: usize) {
        self.peer_snack = tier == 0 && matches!(self.species, 30 | 31);
    }

    /// 房间接收端不以自己的抽数校验主人的结果。每次施放至多接受一次同一张表的有效点心。
    pub(crate) fn accept_snack(
        &mut self,
        catalog: &Catalog,
        archive: &dnf_pvf::Archive,
        item: u32,
    ) -> Result<bool> {
        if !self.peer_snack {
            return Ok(false);
        }
        let rule = Buff::table(catalog, archive, self.species)?;
        if rule.default.item != item && !rule.choices.iter().any(|(_, v)| v.item == item) {
            return Ok(false);
        }
        self.peer_snack = false;
        Ok(true)
    }

    /// 88FAD2..88FADA 用同一个 92B830 全局状态抽一次，角色背包和袖珍罐窗口都不参与。
    pub(super) fn decide_snack(&mut self, assets: &mut Assets) -> Result<()> {
        let draw = assets.particle_random.next_value();
        let buff = Buff::decide(assets.equipped_catalog()?, &assets.pvf, self.species, draw)?;
        self.snack = Some(Snack {
            buff,
            started: None,
            elapsed: 0,
            effect: None,
            pending: None,
        });
        Ok(())
    }

    /// 8901D7..8902AE 在普通动作进入末帧时切换到 [etc motion]，跨帧推进也只能结算一次。
    pub(super) fn advance_snack(
        &mut self,
        assets: &mut Assets,
        audio: &mut SceneAudio,
        actor: u16,
        now: i32,
    ) -> Result<bool> {
        let Some(mut snack) = self.snack.take() else {
            return Ok(false);
        };
        let mut changed = false;
        if let Some(start) = snack.started {
            let elapsed = now.wrapping_sub(start);
            changed = elapsed != snack.elapsed && snack.elapsed < 900;
            snack.elapsed = elapsed;
            // 8902BC 在食用动作结束的同一帧退回待机。下一轮蓄积不等待图标或特效结束。
            if self.extra.is_some() && self.clocks.get(&0).is_some_and(IsEnd) {
                self.ended_extra = self.extra.take().map(|(stage, _)| stage);
                self.charge_started = now;
                self.start(assets, 0, now)?;
                self.advance(actor, audio, now)?;
                changed = true;
            }
        } else if self.motion == Some(3)
            && self.clocks.get(&0).is_some_and(|clock| {
                IsEnd(clock)
                    || clock
                        .frame
                        .is_some_and(|i| i + 1 == clock.clip.frames.len())
            })
        {
            self.extra_motion(assets, snack.buff.motion, None, now)?;
            self.advance(actor, audio, now)?;
            if snack.buff.motion == 5 {
                snack.effect = Some(CreateAnimation(assets.game_animation(SUPER)?, now)?);
            }
            for &sound in snack.buff.sounds(self.species) {
                audio.object_sound_group(
                    [actor, self.species as u16],
                    self.follow.position()[0],
                    -1,
                    Some(sound),
                );
            }
            snack.pending = Some(snack.buff.item);
            snack.started = Some(now);
            changed = true;
        }
        if let Some(clock) = &mut snack.effect {
            changed |= !ProcAnimation(clock, now)?.is_empty();
            if IsEnd(clock) {
                snack.effect = None;
                changed = true;
            }
        }
        if snack.elapsed < 900 || self.extra.is_some() || snack.effect.is_some() {
            self.snack = Some(snack);
        } else {
            self.peer_snack = false;
        }
        Ok(changed)
    }

    /// 890284 检查控制端。旁观者的本地抽取只用于动画，给主人加成以收到的 18h 为准。
    pub(crate) fn take_snack(&mut self) -> Option<u32> {
        self.snack.as_mut()?.pending.take()
    }

    /// 88FFB0..890161 以宠物高度加 20 为锚。首帧空白延迟为 0，第二帧插值上升，末帧停留。
    pub(super) fn draw_snack(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        actor: u16,
        [x, y]: [i32; 2],
    ) -> Result<()> {
        let Some(snack) = &self.snack else {
            return Ok(());
        };
        if let Some(clock) = &snack.effect {
            let id = scene.add_control(
                Control::new(
                    format!("creature-snack-super-{actor}"),
                    [x, y],
                    Parameters::Animation {
                        path: SUPER.to_owned(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, clock, !self.follow.right, 1.)?;
        }
        if snack.started.is_some() && snack.elapsed < 900 {
            let [w, h] = assets.sprite(ICON, snack.buff.icon)?.canvas;
            let mut position = [-w / 2, -h / 2];
            dnf_game::animation::bounds::interpolate_image(
                &mut position,
                &mut [1., 1.],
                [-w / 2, -h / 2 - 30],
                [1., 1.],
                [0, 0],
                None,
                (snack.elapsed as f32 / 300.).clamp(0., 1.),
            );
            crate::layout::image(
                scene,
                assets,
                &format!("creature-snack-{actor}"),
                ICON,
                snack.buff.icon,
                [x + position[0], y - self.height - 20 + position[1]],
            )?;
        }
        Ok(())
    }
}

/// 验证 88F8E7 的包含上界语义、默认物品、两性动作差异和十个图标分派。
#[test]
fn creature_snack_table() -> Result<()> {
    use std::path::Path;
    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let catalog = assets.equipment()?;
    let male = [
        (7314, 1, 4),
        (7315, 3, 7),
        (7316, 4, 0),
        (7317, 5, 5),
        (7313, 0, 2),
    ];
    let female = [
        (7319, 2, 6),
        (7320, 3, 8),
        (7321, 4, 1),
        (7322, 5, 5),
        (7318, 0, 3),
    ];
    let rolls = [
        [0, 20000],
        [20001, 60000],
        [60001, 80000],
        [80001, 85000],
        [85001, 99999],
    ];
    for (species, cases) in [(30, male), (31, female)] {
        for ((item, motion, icon), draws) in cases.into_iter().zip(rolls) {
            for draw in draws {
                let b = Buff::decide(&catalog, &assets.pvf, species, draw)?;
                assert_eq!(b, Buff { item, motion, icon });
                assert_eq!(b.sounds(species).is_empty(), motion == 3);
            }
        }
    }
    Ok(())
}
