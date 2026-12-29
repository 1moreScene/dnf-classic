//! 装扮孔位、徽章和按部位计件的套装，共享 EQU 的属性读取器。
use super::*;

#[derive(Debug, Default, Serialize)]
pub struct Jewel {
    pub mask: u16,
    pub icon: Option<Icon>,
    pub images: BTreeMap<String, Icon>,
    pub texts: BTreeMap<String, TextValue>,
    pub strings: BTreeMap<String, String>,
    pub numbers: SortedMap<i32>,
    pub enchant: Ability,
}

#[derive(Debug)]
pub struct PartSet {
    pub name: TextValue,
    pub slots: BTreeMap<u8, (TextValue, [i32; 2])>,
    pub pieces: BTreeMap<usize, Ability>,
}

/// 9D70D2 按 ETC 中的顺序显示部位，不按装备类型编号重排。
#[derive(Debug)]
pub struct EquipmentPartSet {
    pub slots: Vec<(u8, TextValue)>,
    pub fields: ItemFields,
    pub set: EquipmentSet,
}

#[derive(Debug, Default)]
pub struct AvatarRules {
    pub premium: PremiumRules,
    pub enchanter: Enchanter,
    expert_jobs: BTreeMap<u32, ExpertJob>,
    pub stackables: BTreeMap<u32, Stackable>,
    pub part_sets: BTreeMap<i32, EquipmentPartSet>,
    pub sets: BTreeMap<i32, PartSet>,
    pub jewels: BTreeMap<u32, Jewel>,
}

/// 实例孔位保留原下标，零颜色的记录不参与显示，发送 214 时不能压缩孔号。
#[derive(Debug, Clone, Copy)]
pub struct AvatarSocket {
    pub index: u8,
    pub mask: u16,
    pub jewel: u32,
}

/// 读取五个 u16 孔色和 u32 徽章编号。无正文与五个未开孔都不产生可镶嵌位置。
pub fn avatar_sockets(bytes: &[u8]) -> Result<impl Iterator<Item = AvatarSocket> + '_> {
    ensure!(
        bytes.is_empty() || bytes.len() == 30,
        "invalid avatar sockets length"
    );
    Ok(bytes
        .chunks_exact(6)
        .enumerate()
        .map(|(index, cell)| AvatarSocket {
            index: index as u8,
            mask: u16::from_le_bytes([cell[0], cell[1]]),
            jewel: u32::from_le_bytes([cell[2], cell[3], cell[4], cell[5]]),
        }))
}

/// 8CFD74 顺序匹配 A/B/C/D/S，组合色徽章按位合并。
pub fn socket_type(name: &str) -> Result<u16> {
    let bit = [
        "[A socket]",
        "[B socket]",
        "[C socket]",
        "[D socket]",
        "[S socket]",
    ]
    .iter()
    .position(|&s| s == name)
    .context("unknown socket type")?;
    Ok(1 << bit)
}

impl AvatarType {
    /// 8DDFBD 的每一期独立声明孔数和孔色，不能把相邻期限的孔串起来。
    pub fn socket_plan(&self) -> Result<[u16; 5]> {
        ensure!(self.sockets.len() <= 5, "too many sockets");
        let mut plan = [0; 5];
        for (cell, name) in plan.iter_mut().zip(&self.sockets) {
            *cell = socket_type(name)?;
        }
        Ok(plan)
    }
}

/// 初始化五条实例记录。孔色来自 EQU，徽章编号为零，已获得的物品不能再初始化。
pub fn empty_avatar_sockets(plan: [u16; 5]) -> Vec<u8> {
    let mut bytes = vec![0; 30];
    for (cell, mask) in bytes.chunks_exact_mut(6).zip(plan) {
        cell[..2].copy_from_slice(&mask.to_le_bytes());
    }
    bytes
}

impl Avatar {
    /// 礼包和普通发放没有单件货号，只取该装扮唯一的永久带孔方案。
    pub fn permanent_socket_plan(&self) -> Result<[u16; 5]> {
        let mut plan = [0; 5];
        for row in &self.choices {
            if row.days == 0 && !row.sockets.is_empty() {
                let next = row.socket_plan()?;
                ensure!(plan == [0; 5] || plan == next, "ambiguous avatar sockets");
                plan = next;
            }
        }
        Ok(plan)
    }

    /// 对照完整的销售行检查孔位顺序，允许尚未打孔的旧物品。
    pub fn socket_plans(&self) -> Result<Vec<[u16; 5]>> {
        let mut plans = Vec::new();
        for choice in &self.choices {
            let plan = choice.socket_plan()?;
            if plan != [0; 5] && !plans.contains(&plan) {
                plans.push(plan);
            }
        }
        Ok(plans)
    }
}

impl Jewel {
    /// 仅以 STK 的类型声明识别徽章，不按文件名、目录或编号段分类。
    fn parse(raw: &[u8]) -> Result<Option<Self>> {
        if !raw
            .windows(b"[avatar jewel]".len())
            .any(|s| s.eq_ignore_ascii_case(b"[avatar jewel]"))
        {
            return Ok(None);
        }
        let mut r = Reader::new(raw)?;
        if !r
            .values
            .windows(2)
            .any(|v| v[0].value == "[stackable type]" && v[1].value == "`[avatar jewel]`")
        {
            return Ok(None);
        }
        let mut j = Self::default();
        while r.more() {
            let t = r.tag()?;
            match t.as_str() {
                "[name]" | "[name2]" | "[explain]" => {
                    j.texts.insert(t, r.text()?);
                }
                "[grade]" | "[rarity]" | "[price]" | "[minimum level]" | "[stack limit]"
                | "[value]" | "[usable period]" => {
                    j.numbers.insert(t, r.integer()?);
                }
                "[attach type]" | "[move wav]" => {
                    j.strings.insert(t, r.string()?);
                }
                "[usable job]" => {
                    j.strings.insert(t, job(&mut r, "[all]")?);
                    expect(&mut r, "[/usable job]")?;
                }
                "[icon]" => j.icon = Some(icon(&mut r)?),
                "[field image]" | "[icon mark]" => {
                    j.images.insert(t, icon(&mut r)?);
                }
                "[stackable type]" => {
                    ensure!(r.string()? == "[avatar jewel]", "invalid jewel");
                    j.numbers.insert(t, r.integer()?);
                }
                "[avatar jewel target type]" => {
                    for name in list(&mut r, Reader::string)? {
                        j.mask |= socket_type(&name)?;
                    }
                    expect(&mut r, "[/avatar jewel target type]")?;
                }
                "[enchant]" => {
                    let end = r.values[r.at..].iter().position(|t|
                        t.kind == TokenKind::Tag && t.value.eq_ignore_ascii_case("[/enchant]"))
                        .context("missing [/enchant]")?;
                    let fields = ItemFields::read(Reader {
                        values: r.values.drain(r.at..r.at+end).collect(), at: 0
                    })?;
                    j.enchant = enchant::ability(&fields)?;
                    r.at += 1;
                }
                _ => bail!("unknown avatar jewel tag {t}"),
            }
        }
        ensure!(j.mask != 0 && j.icon.is_some(), "incomplete jewel");
        Ok(Some(j))
    }
}

impl AvatarRules {
    /// 56EF50 按登记号返回本职业的配方、技能和熟练度。
    pub fn expert_job(&self, id: u8) -> Option<&ExpertJob> {
        if id == 1 { Some(&self.enchanter.job) } else { self.expert_jobs.get(&u32::from(id)) }
    }

    /// 所有部位套装保留说明，只有装扮部位另读参与属性合并的 Ability。
    pub(super) fn load(archive: &Archive) -> Result<Self> {
        let mut rules = Self::default();
        rules.premium = PremiumRules::load(archive)?;
        let mut r = Reader::new(&archive.read("etc/equipmentpartset.etc")?)?;
        while r.more() {
            expect(&mut r, "[equipment part set]")?;
            let id = r.integer()?;
            let path = r.string()?;
            let mut slots = BTreeMap::new();
            let mut order = Vec::new();
            while r.peek().is_some_and(|v| v.kind != TokenKind::Tag) {
                let name = r.text()?;
                let part = slot(&r.string()?)?;
                order.push((part, name.clone()));
                ensure!(
                    slots.insert(part, (name, r.integers()?)).is_none(),
                    "duplicate set part"
                );
            }
            expect(&mut r, "[/equipment part set]")?;
            let raw = archive.read(&format!("equipment/{path}"))?;
            let fields =
                ItemFields::parse(&raw).with_context(|| format!("part set {id}: {path}"))?;
            let set = EquipmentPartSet {
                slots: order,
                set: EquipmentSet::from_fields(&fields)
                    .with_context(|| format!("part set {id}: {path}"))?,
                fields,
            };
            ensure!(
                rules.part_sets.insert(id, set).is_none(),
                "duplicate part set {id}"
            );
            if slots.keys().all(|&s| s >= 9) {
                continue;
            }
            let mut doc = Reader::new(&raw)?;
            expect(&mut doc, "[set name]")?;
            let name = doc.text()?;
            let mut pieces = BTreeMap::new();
            while doc.more() {
                expect(&mut doc, "[piece set ability]")?;
                let count = usize::try_from(doc.integer()?)?;
                let mut ability = Ability::default();
                loop {
                    let t = doc.tag()?;
                    if t == "[/piece set ability]" {
                        break;
                    }
                    ability.read(&mut doc, &t)?;
                }
                ensure!(
                    count > 0 && count <= slots.len() && pieces.insert(count, ability).is_none(),
                    "invalid piece count"
                );
            }
            ensure!(
                rules
                    .sets
                    .insert(
                        id,
                        PartSet {
                            name,
                            slots,
                            pieces
                        }
                    )
                    .is_none(),
                "duplicate part set"
            );
        }
        for (id, path) in numbered_paths(&archive.read("stackable/stackable.lst")?)? {
            let path = format!("stackable/{path}");
            let raw = archive.read(&path)?;
            let fields = super::info::catalog_fields(&path, &raw).with_context(|| format!("STK {id}: {path}"))?;
            let mut stackable = Stackable::read(path.clone(), &fields)
                .with_context(|| format!("stackable {id}: {path}"))?;
            stackable.install_use_factory(id);
            if stackable.kind == "[waste]" && let Some(coin) = FortuneCoin::read(id, &fields)? {
                stackable.consumable.get_or_insert_with(Default::default).coin = Some(coin);
            }
            stackable.cera_voucher = super::consumable::cera_voucher(id, &fields);
            // 客户端、频道与 APC 共用物品工厂的恢复参数，保留原始 STK 标签。
            if let Some(rule) = RecoveryItem::from_factory(id, &fields)? {
                stackable.recovery = Some(Box::new(rule));
            }
            // 仅在无限召唤缺少扣料字段且原脚本完全匹配时，使用两种原文共同确认的材料。
            if stackable.kind == "[unlimited waste]"
                && let Some(item) = &mut stackable.consumable
                && item.summon.is_some() && item.costs.is_empty()
            {
                const COSTS: &[(u32, u32, u32, u32)] = include!("described_costs.rs");
                let crc = crc32fast::hash(&raw);
                for &(_, _, material, count) in COSTS.iter().filter(|&&(i, hash, _, _)| i == id && hash == crc) {
                    item.costs.push((material, count));
                }
            }
            rules.stackables.insert(id, stackable);
            if let Some(j) = Jewel::parse(&raw).with_context(|| format!("jewel {id} {path}"))? {
                rules.jewels.insert(id, j);
            } else if fields.field("[enchant]").is_some() || fields.value("[string data]") == "[enchant]" {
                rules.enchanter.register(id, &fields)
                    .with_context(|| format!("enchant {id} {path}"))?;
            }
        }
        rules.expert_jobs = ExpertJob::load_all(archive)?;
        rules.enchanter.job = rules.expert_jobs.remove(&1).context("missing enchanter")?;
        rules.enchanter.check_job()?;
        Ok(rules)
    }

    /// 同时检查孔色、编号、空孔、EQU 顺序和选择项下标，返回实际镶嵌的徽章。
    pub fn validate(&self, a: &Avatar, option: u16, bytes: &[u8]) -> Result<Vec<&Jewel>> {
        ensure!(
            usize::from(option) < a.select_ability.len().max(1),
            "invalid avatar option"
        );
        if bytes.is_empty() {
            return Ok(Vec::new());
        }
        let mut plan = [0; 5];
        let mut result = Vec::new();
        for cell in avatar_sockets(bytes)? {
            plan[usize::from(cell.index)] = cell.mask;
            if cell.jewel != 0 {
                let jewel = self.jewels.get(&cell.jewel).context("unregistered jewel")?;
                ensure!(cell.mask & jewel.mask != 0, "incompatible jewel");
                result.push(jewel);
            }
        }
        ensure!(
            plan == [0; 5] || a.socket_plans()?.contains(&plan),
            "invalid socket plan"
        );
        Ok(result)
    }
}
