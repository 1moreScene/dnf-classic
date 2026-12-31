//! 4A5770 的场景对象池和 54A190 的单个追加量计时器。
use dnf_game::global::animation::{CreateAnimation, IsEnd, ProcAnimation};
use crate::{
    actor_view::Impact, assets::Assets, canvas::SpriteStyle, layout, scene::Scene, town::MapScene,
};
use anyhow::Result;
use dnf_game::{
    character::{active_status::ActiveStatuses, damage::DamageRuntime, runtime::CharacterRuntime},
    combat::damage_number::DamageNumber,
};
use dnf_protocol::peer::HpDamagePacket;
use dnf_pvf::town::Layer;
const COMBO: &str = "common/etc/combo.img";
const CRITICAL: &str = "Common/HitEffect/Animation/CriticalHit.ani";

#[derive(Default)]
pub(crate) struct Numbers {
    active: Vec<(DamageNumber, i32, Option<Impact>)>,
    bonus: Option<Bonus>,
    now: i32,
    mounted: bool,
    sources: std::collections::BTreeMap<([u16; 2], [u16; 2]), Option<[u16; 2]>>,
}
struct Bonus {
    position: [i32; 2],
    value: i32,
    start: i32,
    scale: f32,
}
impl Numbers {
    /// 回放读取真正送到 Combo.img 的字形和伤害，不能用 HP 差反推白字是否显示。
    #[cfg(test)]
    pub(crate) fn displayed_hits(&self) -> Vec<(i32, i32)> {
        self.active.iter().map(|(n, _, _)| (n.base(), n.value)).collect()
    }

    /// 6BE880 在目标结算前请求注销临时攻击。装备追加量沿用 944B49 未找到本机来源的字形，
    /// 不改写控制端用于伤害计算、击杀归属及组队核验的拥有者。
    pub(crate) fn immediate_source(p: &dnf_protocol::peer::StatusObjectPacket) -> Option<[u16; 2]> {
        if p.index == dnf_game::character::active_status::StatusAttack::ABSOLUTE {
            None
        } else {
            p.owner
        }
    }

    /// 15 到 14 之间仅保留这次命中的来源，避免按控制者或已回收对象猜测。
    pub fn remember(&mut self, p: &dnf_protocol::peer::StatusObjectPacket) {
        self.sources
            .insert((p.identity, p.target), Self::immediate_source(p));
    }
    /// 4A5280 上限取自 FCA498，重叠时不挤掉仍存活的数字。
    pub(crate) fn insert(&mut self, number: DamageNumber, now: i32) {
        self.active
            .retain(|(_, start, _)| now.wrapping_sub(*start) < 500);
        if self.active.len() < 30 {
            self.active.push((number, now, None));
        }
    }
    /// 944B49 与 944C4B 分别读取伤害与追加量，HP 差分不参与绘制。
    pub fn hit(
        &mut self,
        p: HpDamagePacket,
        position: [i32; 3],
        own: bool,
        viewer: Option<[u16; 2]>,
        random: &mut DamageRuntime,
        world: &MapScene,
        now: i32,
    ) {
        let own = self
            .sources
            .remove(&(p.attacker, p.target))
            .map_or(own, |id| id.is_some() && id == viewer);
        let received = Some(p.target) == viewer;
        self.insert(
            DamageNumber::hit(p, position[1], own, received, || random.random_value()),
            now,
        );
        if p.additional > 0 {
            let [x, y] = world.screen_position(position, Layer::Normal);
            self.bonus = Some(Bonus {
                position: [x - 50, y - 152],
                value: p.additional,
                start: now,
                scale: 1.,
            });
        }
    }
    /// 各槽独立产生数字，比较本机来源与其他来源在该次更新的净贡献。
    pub fn statuses(
        &mut self,
        states: &mut ActiveStatuses,
        position: [i32; 3],
        height: i32,
        local: [u16; 2],
        received: bool,
        now: i32,
    ) {
        for (value, sources) in states.numbers.drain(..) {
            let own = sources.into_iter().fold(0i32, |sum, (id, n)| {
                if id == Some(local) {
                    sum.wrapping_add(n)
                } else {
                    sum.wrapping_sub(n)
                }
            }) > 0;
            self.insert(
                DamageNumber::periodic(position, height, value, own, received),
                now,
            );
        }
    }
    /// 角色状态和即时命中均在回收物件前记录，房间切换后由场景释放。
    pub fn actor(
        &mut self,
        r: &mut CharacterRuntime,
        local: [u16; 2],
        network: Option<u16>,
        world: &MapScene,
        now: i32,
    ) {
        let pos = r.position();
        let received = r.network_identity == Some(local);
        self.statuses(
            &mut r.resources.statuses,
            pos,
            r.height,
            local,
            received,
            now,
        );
        for value in r.damage.disease_numbers.drain(..) {
            self.insert(
                DamageNumber::periodic(pos, r.height, value, false, received),
                now,
            );
        }
        for p in std::mem::take(&mut r.damage.reports) {
            self.hit(
                p,
                pos,
                p.attacker == local || Some(p.attacker[0]) == network,
                Some(local),
                &mut r.damage,
                world,
                now,
            );
        }
    }
    /// 暴击附加 ANI 跟随五帧主体，追加量按原绘制入口逐次缩小或上移。
    pub fn advance(&mut self, assets: &mut Assets, now: i32) -> Result<()> {
        self.now = now;
        self.active
            .retain(|(_, start, _)| now.wrapping_sub(*start) < 500);
        if let Some(b) = &mut self.bonus {
            let t = now.wrapping_sub(b.start);
            match t {
                0..=199 => b.scale = 0.5 + 0.7 * t as f32 / 200.,
                200..=299 => b.scale = 1.5,
                300..=699 => b.scale = (b.scale - 0.1).max(1.),
                700..=1499 => {
                    b.scale = 1.;
                    b.position[1] -= 1;
                }
                _ => self.bonus = None,
            }
        }
        if !self.mounted && (!self.active.is_empty() || self.bonus.is_some()) {
            assets.mount("dungeon-monster-hud.json")?;
            assets.mount("damage-resources.json")?;
            self.mounted = true;
        }
        for (number, start, extra) in &mut self.active {
            if number.flags & 16 != 0 && extra.is_none() {
                let mut position = number.position;
                position[2] += 20;
                *extra = Some(Impact {
                    position,
                    mirrored: false,
                    path: CRITICAL.into(),
                    animation: CreateAnimation(assets.game_animation(CRITICAL)?, *start)?,
                });
            }
            if let Some(e) = extra {
                ProcAnimation(&mut e.animation, now)?;
            }
        }
        Ok(())
    }
    /// 4A5530 按字形宽减五推进。64×16 表面裁剪在缩放之前完成。
    pub fn draw(&self, scene: &mut Scene, assets: &mut Assets, world: &MapScene) -> Result<()> {
        for (i, (number, start, extra)) in self.active.iter().enumerate() {
            let Some((scale, dy, alpha, effect)) = number.sample(self.now.wrapping_sub(*start))
            else {
                continue;
            };
            let [x, y] = world.screen_position(number.position, Layer::Normal);
            let mut width = 0;
            let mut frames = [(0, 0); 6];
            let digits = number.digits();
            for (slot, d) in frames.iter_mut().zip(digits.bytes()) {
                let frame = number.base() + i32::from(d - b'0');
                *slot = (frame, width);
                width += assets.sprite(COMBO, frame)?.canvas[0] - 5;
            }
            let origin = x - ((width / 2) as f32 * scale) as i32;
            for (j, (frame, dx)) in frames.into_iter().take(digits.len()).enumerate() {
                let offset = (dx as f32 * scale) as i32;
                let id = layout::image(
                    scene,
                    assets,
                    &format!("hit-{i}-{j}"),
                    COMBO,
                    frame,
                    [origin + offset, y + dy],
                )?;
                scene.set_image_clip(
                    id,
                    Some([-offset, 0, (64. * scale) as i32, (16. * scale) as i32]),
                )?;
                scene
                    .sprite_styles
                    .insert(id.index(), style(scale, effect, alpha));
            }
            if let Some(e) = extra
                && !IsEnd(&e.animation)
            {
                e.draw(scene, assets, world, format!("critical-{i}"))?;
            }
        }
        if let Some(b) = &self.bonus {
            b.draw(scene, assets, self.now.wrapping_sub(b.start))?;
        }
        Ok(())
    }
}
/// AD7F30 的单色效果使用白色，普通与加法层保留原像素。
fn style(scale: f32, effect: i16, alpha: u8) -> SpriteStyle {
    SpriteStyle {
        scale: [scale; 2],
        effect,
        effect_rgb: (effect == 5).then_some([255; 3]),
        rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
        ..Default::default()
    }
}
impl Bonus {
    /// 54ADA0 先绘制 112 起的加法层，再用同一组字宽绘制 123 起的前景。
    fn draw(&self, scene: &mut Scene, assets: &mut Assets, t: i32) -> Result<()> {
        let alpha = if t < 700 {
            255
        } else {
            (255. * (1. - t as f32 / 1500.) * 0.5) as u8
        };
        for (base, effect) in [(112, 2), (123, if (200..300).contains(&t) { 5 } else { 0 })] {
            let [mut x, y] = self.position;
            for (i, d) in self.value.to_string().bytes().enumerate() {
                let digit = i32::from(d - b'0');
                let width = assets.sprite(COMBO, 112 + digit)?.canvas[0] - 30;
                x += (width as f32 * if i == 0 { 1. - self.scale } else { self.scale }) as i32;
                let id = layout::image(
                    scene,
                    assets,
                    &format!("additional-{base}-{i}"),
                    COMBO,
                    base + digit,
                    [x, y],
                )?;
                scene
                    .sprite_styles
                    .insert(id.index(), style(self.scale, effect, alpha));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::Canvas, font::Font};
    use dnf_pvf::{town::Map, ui::Document};

    /// 组队 15 与 14 之间按双方身份保留显示来源，装备白字不能改变普通攻击和感电的归属。
    #[test]
    fn damage_number_equipment_source() -> Result<()> {
        use dnf_game::character::active_status::StatusAttack;
        use dnf_protocol::peer::StatusObjectPacket;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        assets.mount("dungeon-resources.json")?;
        let path = "map/lorien/s3.map";
        let map = Map::parse(&assets.pvf.read(path)?)?;
        let world = MapScene::load(&mut assets, path.into(), map, vec![], None)?;
        let mut player = dnf_game::jobs::player::PlayerCharacter::load_job(
            &assets.pvf, 0, [0.; 3], 0, 0, 1, 0,
        )?;
        let mut numbers = Numbers::default();
        let viewer = Some([0x111, 11]);
        let mut p = StatusObjectPacket {
            keep_damage_reaction: false,
            owner: viewer,
            identity: [0xf000, 1],
            target: [0x211, 1],
            index: StatusAttack::ABSOLUTE,
            parameter: 189,
            position: [0; 3],
            contact: [0; 6],
        };
        assert_eq!(Numbers::immediate_source(&p), None);
        let mut report = HpDamagePacket {
            attacker: p.identity,
            target: p.target,
            contact_x_bits: 0,
            contact_remaining: [0; 5],
            damage: 186,
            applied: 0,
            hp: 0,
            critical: false,
            additional: 0,
            response: 0,
        };
        let rng = &mut player.runtime.damage;
        numbers.remember(&p);
        numbers.hit(report, [0; 3], true, viewer, rng, &world, 0);
        assert!(numbers.sources.is_empty());
        assert_eq!(numbers.active[0].0.value, report.damage);
        assert_eq!(numbers.active[0].0.base(), 44);
        p.index = StatusAttack::LIGHTNING;
        assert_eq!(Numbers::immediate_source(&p), viewer);
        numbers.remember(&p);
        numbers.hit(report, [0; 3], false, viewer, rng, &world, 0);
        report.attacker = viewer.unwrap();
        numbers.hit(report, [0; 3], true, viewer, rng, &world, 0);
        assert_eq!(numbers.active[1].0.base(), 143);
        assert_eq!(numbers.active[2].0.base(), 143);
        Ok(())
    }

    /// 使用同版 MAP、Combo.img、CriticalHit.ani 和 NPK 进行离屏渲染，检查两种生命周期。
    #[test]
    fn damage_number_render() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        assets.mount("dungeon-resources.json")?;
        let path = "map/lorien/s3.map";
        let map = Map::parse(&assets.pvf.read(path)?)?;
        let world = MapScene::load(&mut assets, path.into(), map, vec![], None)?;
        let mut font = Font::new(assets.font()?)?;
        let mut numbers = Numbers::default();
        for (i, flags) in [1, 2, 0, 17, 33, 34, 32, 16].into_iter().enumerate() {
            let [x, y] =
                world.ground_position([100 + 150 * (i % 4) as i32, 120 + 100 * (i / 4) as i32]);
            numbers.insert(
                DamageNumber {
                    position: [x, y, 0],
                    value: 12345,
                    flags,
                },
                0,
            );
        }
        numbers.bonus = Some(Bonus {
            position: [240, 310],
            value: 789,
            start: 0,
            scale: 1.,
        });
        for t in [0, 50, 100, 250, 350, 450, 500, 800, 1500] {
            numbers.advance(&mut assets, t)?;
            let mut scene = Scene::from_document(
                "damage",
                Document {
                    encoding: "utf-8-bom",
                    controls: vec![],
                },
                &mut assets,
            )?;
            scene.enable_wide_preview();
            numbers.draw(&mut scene, &mut assets, &world)?;
            let mut canvas = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            assert_eq!(
                canvas.pixels.iter().any(|p| *p != canvas.pixels[0]),
                t < 1500
            );
            assert_eq!(numbers.active.len(), if t < 500 { 8 } else { 0 });
            if let Some(out) = std::env::var_os("DNF_DAMAGE_OUTPUT") {
                canvas.save(&std::path::Path::new(&out).join(format!("damage-{t}.png")))?;
            }
        }
        Ok(())
    }
}
