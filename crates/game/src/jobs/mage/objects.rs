//! 法师运动和定点物件沿用原 15h 宽度。物件派生的子物件不要求另有施法动作。
use super::{
    awakening,
    battle_mage::{chaser, impact, teana},
    dark,
    native::Mage,
    spells, summoner_support as support, warp,
    witch::{broom, devices, potions},
};
use crate::{
    character::runtime::CharacterRuntime, global::object::IsMyControlObject,
    passive_object::ObjectWorld, skill::SkillModifierChain,
};
use anyhow::Result;
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, StationaryObjectPacket};

/// 94500B 仅这些 APC 子件凭存活的已登记父件接收，其他物件继续核验角色和 AIC 许可。
pub(crate) fn apc_parent_only(index:u16)->bool {
    matches!(index, ObjectWorld::ICE_WALL_PIECE | 23042 | 23044 | 23045 | 23057..=23061)
}

/// 玩家还可凭法师本人或相应父件接收四种派生物，不能由此扩大 APC 许可。
pub fn can_have_object_parent(index:u16)->bool {
    apc_parent_only(index) || matches!(index,23038 | 23039 | 23041 | 23046)
}

/// 标记和预警共用物件编号，按原定宽解码器检查方向、第二归属与附加区。
enum SharedStationary {
    Mark(StationaryObjectPacket<25>),
    Wisp(StationaryObjectPacket<41>),
    Storm(StationaryObjectPacket<24>),
    StormAdditional(StationaryObjectPacket<34>),
}

impl SharedStationary {
    /// 物件候选和实际接收使用同一组宽度。次级校验由各自的职业和父件执行。
    fn decode(body: &[u8]) -> Option<Self> {
        if let Ok(p) = StationaryObjectPacket::<25>::decode_body(body)
            && p.index == support::MARK_CONTACT
        {
            return Some(Self::Mark(p));
        }
        if let Ok(p) = StationaryObjectPacket::<41>::decode_body(body)
            && p.index == spells::WARNING
            && p.data[..2] == support::WISP_THUNDER.to_le_bytes()
        {
            return Some(Self::Wisp(p));
        }
        if let Ok(p) = StationaryObjectPacket::<24>::decode_body(body)
            && p.index == spells::WARNING
        {
            return Some(Self::Storm(p));
        }
        if let Ok(p) = StationaryObjectPacket::<34>::decode_body(body)
            && p.index == spells::WARNING
        {
            return Some(Self::StormAdditional(p));
        }
        None
    }

    /// 94500B 与怪物、装备共用预警模板，只有法师的参数和后继编号可由角色入口认领。
    fn candidate(&self, h: &dnf_protocol::peer::PassiveObjectHeader) -> bool {
        const WISP: i32 = 1;
        const STORM: i32 = 2;
        const THUNDER: u16 = 23020;
        match self {
            Self::Mark(_) => h.index == support::MARK_CONTACT,
            Self::Wisp(_) => h.index == spells::WARNING && h.parameter == WISP,
            Self::Storm(p) => h.index == spells::WARNING && h.parameter == STORM && p.data[..2] == THUNDER.to_le_bytes(),
            Self::StormAdditional(p) => h.index == spells::WARNING && h.parameter == STORM && p.data[..2] == THUNDER.to_le_bytes(),
        }
    }
}

/// 94500B 同号预警还要按附加区宽度、参数和目标索引识别，怪物和装备先各自认领。
pub fn stationary_spell_object(h:&dnf_protocol::peer::PassiveObjectHeader,body:&[u8])->bool {
    !h.moving && (can_have_object_parent(h.index) ||
        matches!(h.index,23001..=23006 | 23008 | 23011 | 23015 | 23016 | spells::ICE_WALL |
            23023..=23028 | 23030..=23032 | 23037 | 23040 | 23043 | 30550 | 30551)
        || devices::TEMPLATES.contains(&h.index)
        || matches!(h.index, support::MARK_CONTACT | spells::WARNING)
            && SharedStationary::decode(body).is_some_and(|p| p.candidate(h)))
}

impl Mage {
    /// 944F0D 保留完整运动块，概率档位与创建席在实际技能处复核。
    pub(in crate::jobs) fn receive_moving(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        p: PassiveObjectPacket<ParticleMovement>,
        seat: u8,
        quality: usize,
    ) -> Result<bool> {
        if matches!(p.index, support::TARGET_IT_BALL | support::NAIAS_WAVE) {
            if IsMyControlObject(r) {
                return Ok(false);
            }
            return self.support.receive_moving(r, world, modifier, p, seat);
        }
        if p.index == devices::FROST_SPIN {
            return self.devices.receive_moving(r, world, modifier, p, seat);
        }
        if p.index == dark::VOID {
            return self.dark.receive_moving(r, world, modifier, p, seat);
        }
        if awakening::ELEMENTAL_SHOWER.contains(&p.index) {
            return self
                .awakening
                .receive_moving(r, world, modifier, p, seat, quality);
        }
        self.spells.receive_moving(r, world, modifier, p, seat)
    }
    /// 94500B 不同长度和模板的同号物件各走原接收器。角色创建须装载该职业实例。
    pub(in crate::jobs) fn receive_stationary<const N: usize>(
        mage: Option<&mut Self>,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        p: StationaryObjectPacket<N>,
        seat: u8,
    ) -> Result<bool> {
        let Some(mage) = mage else { return Ok(false) };
        if matches!(
            (p.index, N),
            (support::FIRE_SACRIFICE, 27)
                | (support::DARK_SACRIFICE, 21)
                | (support::MARK_CONTACT, 25)
        ) || (p.index == spells::WARNING
            && N == 41
            && p.data[..2] == support::WISP_THUNDER.to_le_bytes())
        {
            if IsMyControlObject(r) {
                return Ok(false);
            }
            return mage.support.receive(r, world, modifier, p, seat);
        }
        if p.index == spells::WARNING {
            return mage
                .storm
                .receive_warning(r, &mage.spells, world, modifier, p, seat);
        }
        if devices::TEMPLATES.contains(&p.index) {
            return mage.devices.receive(r, modifier, world, p, seat);
        }
        if p.index == warp::DECOY {
            return mage.warp.receive(r, modifier, world, &p, seat);
        }
        if chaser::ordinary(p.index)
            || matches!(
                u32::from(p.index),
                chaser::CHASERS_EXPLOSION | chaser::BELLATRIX_CHASER
            )
        {
            return mage.chaser.receive(r, modifier, world, p, seat);
        }
        if matches!(
            p.index,
            impact::POKE_THROW_SUB | impact::DRAGON_SPEAR_EXPLOSION | impact::DRAGON_SPEAR_FINAL
        ) {
            return mage.battle.impacts.receive(r, modifier, world, &p, seat);
        }
        if p.index == broom::BROOM_SPIN_CRASH {
            return mage.broom.receive_crash(r, modifier, world, &p, seat);
        }
        if matches!(p.index, dark::SUN_BURST | dark::BLACK_HOLE) {
            return mage.dark.receive_stationary(r, world, modifier, p, seat);
        }
        mage.spells.receive_stationary(r, world, modifier, p, seat)
    }
    /// 752A02 先按定宽附加区和模板二次核对。冰墙、药瓶与爆炸物件仍可由其对象世界接收。
    pub(in crate::jobs) fn receive_stationary_body(
        mage: Option<&mut Self>,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        // 94500B 装置各自的附加区长度由发送分支确定，雪人弹另走粒子协议。
        macro_rules! device {
            ($n:literal) => {
                if let Ok(p) = StationaryObjectPacket::<$n>::decode_body(body)
                    && (devices::stationary(p.index, $n) || ($n == 3 && chaser::ordinary(p.index)))
                {
                    return Self::receive_stationary(mage, r, world, modifier, p, seat);
                }
            };
        }
        device!(0);
        device!(2);
        device!(3);
        device!(21);
        device!(23);
        device!(8);
        device!(14);
        device!(33);
        device!(46);
        if let Ok(p) = StationaryObjectPacket::<27>::decode_body(body)
            && p.index == support::FIRE_SACRIFICE
        {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<21>::decode_body(body)
            && p.index == support::DARK_SACRIFICE
        {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Some(shared) = SharedStationary::decode(body) {
            return match shared {
                SharedStationary::Mark(p) => Self::receive_stationary(mage, r, world, modifier, p, seat),
                SharedStationary::Wisp(p) => Self::receive_stationary(mage, r, world, modifier, p, seat),
                SharedStationary::Storm(p) => Self::receive_stationary(mage, r, world, modifier, p, seat),
                SharedStationary::StormAdditional(p) => Self::receive_stationary(mage, r, world, modifier, p, seat),
            };
        }
        if let Ok(p) = StationaryObjectPacket::<2>::decode_body(body)
            && (chaser::ordinary(p.index) || u32::from(p.index) == chaser::BELLATRIX_CHASER)
        {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<4>::decode_body(body)
            && u32::from(p.index) == chaser::CHASERS_EXPLOSION
        {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<23>::decode_body(body)
            && p.index == spells::ACID_CLOUD
        {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<3>::decode_body(body)
            && p.index == spells::LAVA_POTION_THROW
        {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<2>::decode_body(body)
            && matches!(p.index, potions::DOLL_GREAT_SUCCESS | potions::DOLL_SUCCESS)
        {
            let Some(mage) = mage else { return Ok(false) };
            return mage
                .spells
                .potions
                .receive_doll_explosion(r, world, modifier, p, seat);
        }
        let mut source = crate::skill::SkillSource {
            skills: &r.skills,
            modifier,
        };
        if let Ok(p) = StationaryObjectPacket::<2>::decode_body(body)
            && matches!(
                u32::from(p.index),
                ObjectWorld::ACID_CLOUD_THUNDER | ObjectWorld::LAVA_POTION_EXPLOSION
            )
        {
            return world.receive_potion_child(p, seat, now, &mut source);
        }
        if let Ok(p) = StationaryObjectPacket::<15>::decode_body(body)
            && u32::from(p.index) == ObjectWorld::LAVA_POTION
        {
            return world.receive_potion_child(p, seat, now, &mut source);
        }
        if let Ok(p) = StationaryObjectPacket::<33>::decode_body(body)
            && u32::from(p.index) == ObjectWorld::LAVA_POTION
        {
            return world.receive_potion_child(p, seat, now, &mut source);
        }
        if let Ok(p) = StationaryObjectPacket::<37>::decode_body(body)
            && p.index == teana::EXPLOSION
        {
            let Some(mage) = mage else { return Ok(false) };
            return mage
                .teana
                .receive_bellatrix_explosion(r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<20>::decode_body(body)
            && p.index == spells::ICE_WALL
        {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<8>::decode_body(body)
            && p.index == spells::ICE_FIELD
        {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<0>::decode_body(body)
            && p.index == ObjectWorld::ICE_WALL_PIECE
        {
            return world.receive_wall_piece(p, seat, now);
        }
        if let Some(owner) = r.network_identity
            && let Ok(p) = StationaryObjectPacket::<2>::decode_with_secondary(body, owner)
            && p.index == dark::SUN_BURST
        {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<18>::decode_body(body)
            && p.index == dark::BLACK_HOLE
        {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<22>::decode_body(body) {
            if u32::from(p.index) != ObjectWorld::FROST_EXPLOSION
                || p.owner != r.network_identity
                || IsMyControlObject(r)
            {
                return Ok(false);
            }
            return world.receive_frost_explosion(
                p,
                dnf_protocol::peer::passive_network(seat),
                now,
            );
        }
        if let Ok(p) = StationaryObjectPacket::<2>::decode_body(body) {
            if !matches!(
                p.index,
                spells::LAUNCH_BLACK_CAT
                    | impact::DRAGON_SPEAR_EXPLOSION
                    | impact::DRAGON_SPEAR_FINAL
            ) {
                return Ok(false);
            }
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<0>::decode_body(body) {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<4>::decode_body(body) {
            if p.index == impact::POKE_THROW_SUB {
                return Self::receive_stationary(mage, r, world, modifier, p, seat);
            }
            if u32::from(p.index) != ObjectWorld::JOL_EXPLOSION
                || IsMyControlObject(r)
                || p.owner != r.network_identity
            {
                return Ok(false);
            }
            return world.receive_mage_explosion(p, dnf_protocol::peer::passive_network(seat), now);
        }
        if let Ok(p) = StationaryObjectPacket::<6>::decode_body(body) {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<10>::decode_body(body) {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<39>::decode_body(body) {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        if let Ok(p) = StationaryObjectPacket::<52>::decode_body(body) {
            return Self::receive_stationary(mage, r, world, modifier, p, seat);
        }
        Ok(false)
    }
}
