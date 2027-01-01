//! 地面物品更新、角色拾取入口及频道分配结果。
use dnf_game::global::object::GetState;
use super::*;
use dnf_game::{
    character::{runtime::CharacterRuntime, state::CharacterState},
    particle_scene::GraphicSource,
    world::{CNRDMap, CollisionFootprint},
};
use rand::Rng;
use std::sync::Arc;

pub(in crate::dungeon) struct Loot {
    pub(super) choice: Option<GetItem>,
    pub(in crate::dungeon) selected: Option<u16>,
    pub(super) pickups: Vec<feedback::Pickup>,
    pub(in crate::dungeon) sounds: Vec<&'static str>,
    sparkle: Arc<GraphicSource>,
    pub(super) dice: Vec<Dice>,
    notices: Vec<PickupNotice>,
}
struct PickupNotice {
    item: GroundItem,
    winner: u16,
    points: [u8; 4],
    gold: [Option<u32>; 4],
}
pub(super) struct Dice {
    pub points: [u8; 4],
    pub winner: u16,
    started: i32,
    layers: [crate::animation::Player; 2],
}

/// 4A1E51 和 4A20B3 都从本轮实际触发时间重新取模。
pub(super) fn next_sparkle(now: i32) -> i32 {
    now.wrapping_add(1500 + rand::rng().random_range(0..1000))
}
impl Loot {
    /// 44EE8B 的图形模板按房间共享，每件物品只保存下次发射时钟。
    pub(super) fn load(assets: &Assets) -> Result<Self> {
        Ok(Self {
            choice: None,
            selected: None,
            pickups: vec![],
            sounds: vec![],
            dice: vec![],
            notices: vec![],
            sparkle: GraphicSource::load(
                &assets.pvf,
                "common/commoneffect/particle/fielditemparticle.ptl",
            )?,
        })
    }
}
impl RoomCombat {
    /// 54F382 逐个检查类型 121h 的平面坐标。选择中和等待频道确认的实例仍在地面表。
    pub(super) fn drop_in_gate(ground: &BTreeMap<u16, Drop>, gate: &dnf_game::dungeon::PathGate) -> bool {
        ground.values().any(|drop| {
            let [x, y, _] = drop.position;
            gate.contains([x, y])
        })
    }

    /// 51C9F0 枚举已落地对象，51C0D0 用角色足迹与 CF81DD 初始化的 48×36 范围相交。
    pub(in crate::dungeon) fn before_input(
        &mut self,
        actor: &mut CharacterRuntime,
        map: &CNRDMap,
        now: i32,
    ) -> Result<Option<u16>> {
        let elapsed = now.wrapping_sub(self.ground_time).max(0) as u64;
        self.loot.pickups.retain_mut(|p| p.advance(elapsed));
        self.ground_time = now;
        if actor.hp.dead {
            self.loot.choice = None;
        }
        let foot = actor.collision_footprint();
        let mut nearest = None;
        let mut reachable = None;
        for d in self.ground.values_mut() {
            let airborne = d.motion.is_some();
            d.advance(now, Some(map))?;
            if d.motion.is_some() {
                continue;
            }
            // 4A20F4 仅在首次触地时读虚函数 +40，重试落点和折返均不重复发声。
            if airborne && d.item.index == 0 {
                self.loot.sounds.push(gold_field(d.item.additional).1);
            }
            if d.check_at.is_some_and(|at| now.wrapping_sub(at) >= 0) {
                let area = reachable.get_or_insert_with(|| map.walkable_area(foot));
                d.check_ground(area.as_ref(), now);
            }
            let [x, y, z] = d.position;
            if now.wrapping_sub(d.sparkle_at) >= 0 {
                self.deaths
                    .scene
                    .emit_at(&self.loot.sparkle, [x, y, z + 1], true, now)?;
                d.sparkle_at = next_sparkle(now);
            }
            if !foot.overlaps(&CollisionFootprint {
                position: d.position,
                width: 48,
                depth: 36,
                ..foot
            }) {
                continue;
            }
            let distance = (i64::from(x) - i64::from(foot.position[0])).pow(2)
                + (i64::from(y) - i64::from(foot.position[1])).pow(2);
            if nearest.is_none_or(|(best, _)| distance < best) {
                nearest = Some((distance, d.item.uid));
            }
        }
        for dice in &mut self.loot.dice {
            let dt = now.wrapping_sub(dice.started).max(0) as u64;
            dice.started = now;
            for layer in &mut dice.layers {
                layer.advance(dt);
            }
        }
        self.loot.dice.retain(|v| !v.layers[0].state.finished);
        self.loot.selected = nearest.map(|(_, uid)| uid).filter(|_| !actor.hp.dead);
        actor.pickup_target = if GetState(&actor.action) == CharacterState::Standing
            && !actor.hp.dead
            && self.loot.choice.is_none()
            && !self.moving
        {
            self.loot.selected
        } else {
            None
        };
        Ok(actor.pickup_target)
    }
    /// 884D30 只能锁定已经落地且本角色有拾取资格的目标，地面身份由服务端给定。
    pub(in crate::dungeon) fn creature_drops(&self, owner:u16)->impl Iterator<Item=(u16,[i32;3])> + '_ {
        self.ground.values().filter(move |d| d.motion.is_none() && (d.item.owner==u16::MAX || d.item.owner==owner))
            .map(|d|(d.item.uid,d.position))
    }

    /// 确认、撤下或另一席拾取会使原地面编号失效，已发请求不再重复发送。
    pub(in crate::dungeon) fn creature_drop(&self,uid:u16)->Option<[i32;3]> {
        self.ground.get(&uid).filter(|d|d.motion.is_none()).map(|d|d.position)
    }

    /// 4E92B6 只从本地角色实际进入状态 13 时提交请求，选择窗口不提前领取物品。
    pub(in crate::dungeon) fn begin_pickup(
        &mut self,
        uid: u16,
        [x, y, _]: [i32; 3],
        out: &mut Vec<(u16, Vec<u8>)>,
    ) -> Result<()> {
        let d = self.ground.get(&uid).context("missing pickup target")?;
        let request = GetItem {
            uid,
            kind: if d.choice { 4 } else { d.rarity },
            actor_position: [x as u16, y as u16],
            item_position: [d.position[0] as u16, d.position[1] as u16],
            random: rand::random(),
        };
        if d.choice {
            self.loot.choice = Some(request);
        } else {
            out.push((GET_ITEM, request.body()));
        }
        Ok(())
    }
    /// 42D4A5 以地面 UID 区分金币分账和物品点数。通知 14 独立更新胜者库存。
    pub(super) fn confirm_pickup(
        &mut self,
        r: &mut Reader<'_>,
        seat: u8,
        assets: &mut Assets,
    ) -> Result<()> {
        let uid = r.u16()?;
        let picker = r.u16()?;
        let Some(drop) = self.ground.get(&uid) else {
            return Ok(());
        };
        let mut notice = PickupNotice {
            item: drop.item,
            winner: picker,
            points: [0; 4],
            gold: [None; 4],
        };
        if drop.item.is_gold() {
            for amount in &mut notice.gold {
                let active = r.u8()?;
                let value = r.u32()?;
                if active != 0 {
                    let _extra = r.u8()?;
                    *amount = Some(value);
                }
            }
        } else {
            notice.points = r.take(4)?.try_into()?;
            notice.winner = r.u16()?;
            let _slot = r.u16()?;
            let _space = r.u8()?;
        }
        let _extra = r.u32()?;
        r.finish()?;
        let points = notice.points;
        let winner = notice.winner;
        if !notice.item.is_gold() {
            if points.iter().any(|v| *v != 0) {
                if points.get(usize::from(seat)).is_some_and(|v| *v != 0) {
                    self.loot.sounds.push("DICE_ROLL");
                    self.loot.sounds.push(
                        if points[usize::from(seat)] == *points.iter().max().unwrap() {
                            "DICE_GET"
                        } else {
                            "DICE_OUT"
                        },
                    );
                }
                self.loot.dice.push(Dice {
                    points,
                    winner,
                    started: self.ground_time,
                    layers: [
                        dice_layer(assets, "common/etc/animation/diceglow.ani")?,
                        dice_layer(assets, "common/etc/animation/dice.ani")?,
                    ],
                });
            }
        }
        if notice.item.is_gold() {
            for (seat, amount) in notice.gold.iter().enumerate() {
                if let Some(amount) = amount {
                    self.loot
                        .pickups
                        .push(feedback::Pickup::gold(assets, seat as u8, *amount)?);
                }
            }
        } else {
            let rolled = points.iter().any(|&v| v != 0);
            self.loot.pickups.push(feedback::Pickup::item(
                assets,
                winner,
                notice.item.index,
                rolled,
            )?);
        }
        if self.loot.selected == Some(uid) {
            self.loot.selected = None;
        }
        self.loot.notices.push(notice);
        self.ground.remove(&uid);
        if self.loot.choice.as_ref().is_some_and(|v| v.uid == uid) {
            self.loot.choice = None;
        }
        self.loot.sounds.push("ITEM_PICK");
        Ok(())
    }
}
/// 4EF9F4、4EFC06 只改本次实例的十帧位移和延迟，保留原 ANI 图像和加色。
fn dice_layer(assets: &mut Assets, path: &str) -> Result<crate::animation::Player> {
    let mut clip = (*assets.animation(path)?).clone();
    let heights = [0, -40, -80, -40, 0, -20, -40, -20, 0, 0];
    ensure!(clip.frames.len() == heights.len(), "unexpected dice frames");
    for (i, (frame, y)) in clip.frames.iter_mut().zip(heights).enumerate() {
        frame.position[1] = y;
        frame.delay = 25;
        frame.interpolate = matches!(i, 2 | 3 | 6 | 7);
    }
    Ok(crate::animation::Player::new(Arc::new(clip)))
}
impl DungeonScene {
    /// 42D612、44B8A0 直接写入系统消息 18 和 20。按服务器原席位拼接点数与角色名。
    pub(in crate::dungeon) fn pickup_notices(
        &mut self,
        assets: &Assets,
        local: u16,
        ui: &mut crate::game_ui::GameUi,
    ) -> Result<()> {
        // 四人副本的分配通知不适用于决斗场，不能用八席的编号索引队伍。
        if self.pvp.is_some() || self.war.is_some() || self.combat.loot.notices.is_empty() {
            return Ok(());
        }
        let mut names = [None; 4];
        let seat = usize::from(self.local_seat.unwrap_or_default());
        names[seat] = Some(self.view.character.name.as_str());
        for m in &self.others {
            names[usize::from(m.seat)] = Some(&m.name);
        }
        for notice in self.combat.loot.notices.drain(..) {
            if notice.winner == local && !notice.item.is_gold() && notice.points == [0; 4] {
                self.combat.loot.sounds.push("GET_ITEM");
            }
            let strings = &assets.strings;
            if notice.item.is_gold() {
                for (i, amount) in notice.gold.into_iter().enumerate() {
                    let (Some(n), Some(name)) = (amount, names[i]) else {
                        continue;
                    };
                    let template = strings.getStr(if i == seat { 0x499 } else { 0x49a })?;
                    ui.chatting.system_notice(
                        18,
                        template
                            .replace("%u", &n.to_string())
                            .replacen("%s", name, 1),
                    );
                }
                continue;
            }
            if notice.points.iter().any(|&v| v > 0) {
                let mut line = strings.getStr(0x28d)?.to_owned();
                for (i, n) in notice.points.into_iter().enumerate() {
                    if n > 0
                        && let Some(name) = names[i]
                    {
                        line.push_str(&format!(" {name}[{n}]"));
                    }
                }
                ui.chatting.system_notice(20, line);
            }
            let catalog = assets.equipped_catalog()?;
            let fields = catalog.item_info(&assets.pvf, notice.item.index)?;
            let Some(text) = fields.field("[name]").and_then(|f| f.text.as_ref()) else {
                continue;
            };
            let Some(name) = assets.optional_script_text(text)? else {
                continue;
            };
            let qty = if catalog.0.contains_key(&notice.item.index) {
                1
            } else {
                notice.item.additional
            };
            let line = if notice.winner == local {
                strings.getStr(0x49b)?.to_owned()
            } else if let Some(m) = self
                .others
                .iter()
                .find(|m| m.active.actor_id == notice.winner)
            {
                strings.getStr(0x49c)?.replacen("%s", &m.name, 1)
            } else {
                continue;
            };
            ui.chatting.system_notice(
                20,
                line.replace("%d", &qty.to_string())
                    .replacen("%s", &name, 1),
            );
        }
        Ok(())
    }
    /// 窗口持有本房号对应的物品，换房、死亡或其他队员先行拾取时失效。
    pub(crate) fn loot_choice(&self) -> Option<u32> {
        let request = self.combat.loot.choice.as_ref()?;
        Some(self.combat.ground.get(&request.uid)?.item.index)
    }
    /// 窗口打开时截获游戏按键。
    pub(crate) fn choosing_loot(&self) -> bool {
        self.loot_choice().is_some()
    }
    /// 9D0EC8 三个按钮分别提交 0、关闭和提交 1。
    pub(crate) fn loot_click(&mut self, name: &str) -> bool {
        let choice = match name {
            "loot:accept" => Some(false),
            "loot:roll" => Some(true),
            "loot:cancel" | "loot:close" => None,
            _ => return false,
        };
        let Some(request) = self.combat.loot.choice.take() else {
            return false;
        };
        if let Some(roll) = choice {
            self.commands.push((GET_ITEM, request.choice_body(roll)));
        }
        true
    }
    /// 42D6CB 只给本次有点数的角色创建两层动画，跟随角色头顶上方 20。
    pub(in crate::dungeon) fn draw_dice(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        local: &ActiveCharacter,
    ) -> Result<()> {
        for (index, dice) in self.combat.loot.dice.iter().enumerate() {
            for (seat, owner) in std::iter::once((self.local_seat.unwrap_or_default(), local))
                .chain(self.others.iter().map(|m| (m.seat, &m.active)))
            {
                if dice.points[usize::from(seat)] == 0 {
                    continue;
                }
                let actor = &owner.player.runtime;
                let [x, y, z] = actor.position();
                let [px, py] = self
                    .world
                    .screen_position([x, y, z + actor.height + 20], Layer::Normal);
                for (n, layer) in dice.layers.iter().enumerate() {
                    let frame = layer.visual();
                    let Some((image, number)) = frame.image else {
                        continue;
                    };
                    let [dx, dy] = frame.position.map(|v| (v as f32 * 0.8) as i32);
                    let id = crate::layout::image(
                        scene,
                        assets,
                        &format!("loot-dice-{index}-{seat}-{n}"),
                        &image,
                        number,
                        [px + dx, py + dy],
                    )?;
                    scene.sprite_styles.insert(
                        id.index(),
                        crate::canvas::SpriteStyle {
                            effect: frame.effect,
                            scale: [0.8; 2],
                            rgba: frame.rgba,
                            ..Default::default()
                        },
                    );
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
include!("loot_test.rs");

impl DungeonScene {
    /// 42DB73 战场物品不掷点。非拾取人只移除地面对象，金额和槽号必须对应本人的物品类别。
    pub(crate) fn war_pickup(
        &mut self, assets: &mut Assets, local: u16, uid: u16, actor: u16,
        gain: Option<dnf_protocol::warroom::Gain>,
    ) -> Result<()> {
        use dnf_protocol::warroom::Gain;
        let c = &mut self.combat;
        let Some(drop) = c.ground.get(&uid) else { return Ok(()) };
        match (actor == local, drop.item.is_gold(), gain) {
            (false, _, None) => {}
            (true, true, Some(Gain::Gold(value))) => {
                let seat = self.local_seat.context("missing war seat")?;
                c.loot.pickups.push(feedback::Pickup::gold(assets, seat, value)?);
                c.loot.sounds.push("ITEM_PICK");
            }
            (true, false, Some(Gain::Slot(_))) => {
                c.loot.pickups.push(feedback::Pickup::item(assets, actor, drop.item.index, false)?);
                c.loot.sounds.push("GET_ITEM");
            }
            _ => anyhow::bail!("unexpected war item receipt"),
        }
        if c.loot.selected == Some(uid) { c.loot.selected = None; }
        if c.loot.choice.as_ref().is_some_and(|v| v.uid == uid) { c.loot.choice = None; }
        c.ground.remove(&uid);
        Ok(())
    }
}
