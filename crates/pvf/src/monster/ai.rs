//! 9036F0 的难度表与 53CA70 读取的 AI 决策。怪物与 AI 角色共享分支和导入。
use super::{Declaration, MonsterDocument};
use crate::passive_object::declarations_with;
use anyhow::{Result, ensure};
pub mod character;
pub mod key;

/// 9038E6、900150 和 900180 共用 89EB00。已有任一目录分隔符时保留归档路径。
pub(super) fn script_path(owner: &str, directory: &str, name: &str) -> Result<String> {
    if name.contains(['/', '\\']) {
        Ok(crate::normalize_path(name))
    } else {
        super::relative(owner, &format!("{directory}/{name}"))
    }
}

/// 5426B6 按原词法类型分派。带引号的数字与 [return str] 一样走名称表。
fn statements(raw: &[u8]) -> Result<Vec<Declaration>> {
    use crate::script::TokenKind;
    declarations_with(raw, |previous, token| {
        if token.kind != TokenKind::Quoted {
            return;
        }
        if let Some(row) = previous.filter(|row| row.values.is_empty()) {
            if row.tag == "[return]" {
                row.tag = "[return str]".into();
                return;
            }
            if matches!(
                row.tag.as_str(),
                "[return str]" | "[import ai]" | "[check key cooltime]"
            ) {
                return;
            }
        }
        // 542227、54222C 的结构读取同时接受类型 7 和 5。只在 AI 内应用此规则。
        let value = &token.value[1..token.value.len() - 1];
        if value.starts_with('[') && value.ends_with(']') {
            token.kind = TokenKind::Tag;
            token.value = value.to_owned();
        }
    })
}

#[derive(Debug)]
pub struct Pattern {
    pub scripts: [Vec<Option<String>>; 4],
    pub think_term: i32,
    pub destination_term: i32,
    pub keep_distance: i32,
    pub intelligence: [i32; 3],
    pub vision: i32,
    pub back_vision: i32,
}

impl MonsterDocument {
    /// 904AC8 先单独处理 MOB 的 warlike，不能把它代替 903C5E 的 intelligence 第一项。
    pub fn pattern(&self, owner: &str) -> Result<Pattern> {
        self.read_pattern(owner, false)
    }

    /// 两种所有者共用时间、智能和视野字段的读取，只在文件路径上区分目录。
    fn read_pattern(&self, owner: &str, character: bool) -> Result<Pattern> {
        let number = |tag| self.last(tag).map(|d| d.integer(0)).transpose();
        // 55939C → 4D7420 重置模板 AI。4D7428 写两个时间，4D74EE 写智能和前后视野。
        // 8A035B 让 AIC 走公共读取器。903C24 与 903C5E 都写 +238，按声明顺序覆盖。
        let mut intelligence = [100, 100, 5000];
        for d in &self.0 {
            match d.tag.as_str() {
                "[intelligence]" => intelligence = d.numbers()?,
                "[warlike]" if character => intelligence[0] = d.integer(0)?,
                _ => {}
            }
        }
        Ok(Pattern {
            scripts: self.pattern_paths(owner, character)?,
            think_term: number("[think term]")?.unwrap_or(1000),
            destination_term: number("[destination change term]")?.unwrap_or(1000),
            // 4D74F3 写入默认值，903B7C 仅覆盖模板 +220。
            keep_distance: number("[keep distance with target]")?.unwrap_or(100),
            intelligence,
            vision: number("[vision]")?.unwrap_or(1500),
            back_vision: number("[back vision]")?.unwrap_or(1500),
        })
    }
}

impl Pattern {
    /// 5483A0…5483C7 整个难度表为空才改用普通难度，不能逐格回填。
    pub fn scripts(&self, difficulty: u8) -> Result<&[Option<String>]> {
        ensure!(difficulty < 4, "invalid AI difficulty {difficulty}");
        let row = &self.scripts[usize::from(difficulty)];
        Ok(if row.is_empty() {
            &self.scripts[0]
        } else {
            row
        })
    }
}

/// 53A440 引用 OperatingValue.lst。参数值仅在模板装载时查一次。
#[derive(Default)]
pub struct OperatingValues(std::collections::BTreeMap<String, f32>);
impl OperatingValues {
    /// 53A23D…53A3DE 读取名称与单精度值，保留首次登记。
    pub fn load(pvf: &crate::Archive) -> Result<Self> {
        let doc = MonsterDocument::parse(&pvf.read("aicharacter/operatingvalue.lst")?)?;
        let mut values = Self::default();
        let (pairs, tail) = doc.field("")?.values.as_chunks::<2>();
        ensure!(tail.is_empty(), "unpaired AI operating value");
        for [name, value] in pairs {
            values
                .0
                .entry(name.clone())
                .or_insert(crate::script::float_value(value)?);
        }
        Ok(values)
    }
    /// 数值与带名称的枚举共享操作数槽。
    fn number(&self, token: &str) -> Option<f32> {
        self.0
            .get(token)
            .copied()
            .or_else(|| crate::script::float_value(token).ok())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Area(pub [f32; 4]);
impl Area {
    /// 53A6E0 先从原点加减单精度距离，再将四条边向零截断。朝左互换前后。
    pub fn contains(self, from: [i32; 3], to: [i32; 3], right: bool) -> bool {
        let [front, back, up, down] = self.0;
        let [left, right] = if right { [back, front] } else { [front, back] };
        let inside = |start: i32, end: i32, a: f32, b: f32| {
            let low = (f64::from(start) - f64::from(a)) as i32;
            let high = (f64::from(start) + f64::from(b)) as i32;
            (low..=high).contains(&end)
        };
        inside(from[0], to[0], left, right) && inside(from[1], to[1], up, down)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Query {
    /// 53B384 只枚举活动对象，与带类型和编号筛选的 53BB92 分开。
    Enemies(Area),
    Count {
        area: Area,
        team: i32,
        kind: i32,
        index: i32,
    },
    PartySize,
    TargetDistance,
    AttackEnabled(usize, usize),
}

#[derive(Debug, Clone, Copy)]
pub struct Context {
    pub from: [i32; 3],
    pub to: [i32; 3],
    pub right: bool,
    pub hp: [i32; 2],
    pub level: i32,
    pub state: i32,
    pub target_state: i32,
    pub command: i32,
    pub random: i32,
}

#[derive(Debug)]
pub enum Variable {
    Health,
    CurrentHp,
    MyState,
    TargetState,
    TargetDistance,
    Random,
    Level,
    LastResult,
    Command,
    External(Field),
}

/// 545770 和事件入口写入的变量，由当前求值环境提供，未写入与数值零分开。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Mp,
    CurrentMp,
    PartyHp,
    AttackSuccess,
    Hit,
    Distance,
    UseSkill,
    Combo,
    CubeItemNumber,
    SecondType,
}

/// FD0D6C…FD0E24 与 53C33E 的操作分派，保留原始索引和有符号参数。
#[derive(Debug, Clone, Copy)]
pub enum Operation {
    Value(Field),
    MyActiveStatus(i32),
    TargetActiveStatus(i32),
    SetFriendCharacter(i32),
    SetFriendMonster(i32),
    SetFriendObject(i32),
    SetTargetMonster(i32, i32),
    SetBound(Area),
    MyAttack(i32),
    PreviousHp,
    CheckUseSkill(i32),
    CheckSkillOn(i32),
    SetPartyMember(i32),
    PartyMemberAlive,
    CheckItemSlotCooltime(i32),
    CheckKeyCooltime(i32),
    CheckPartyBuffOn(i32, i32),
    SkillCooltimeCorrection(i32, f32),
    DamageCheck(i32),
}

#[derive(Debug)]
pub enum Comparison {
    Equal(f32),
    Less(f32),
    AtMost(f32),
    Greater(f32),
    AtLeast(f32),
    Range(f32, f32),
}
impl Comparison {
    /// 54284E 的相等比较按当前值绝对值乘 D0A438，范围两端都包含。
    fn check(&self, n: f32) -> bool {
        match *self {
            Self::Equal(x) => {
                (f64::from(n) - f64::from(x)).abs() <= f64::from(n.abs()) * f64::from(f32::EPSILON)
            }
            Self::Less(x) => n < x,
            Self::AtMost(x) => n <= x,
            Self::Greater(x) => n > x,
            Self::AtLeast(x) => n >= x,
            Self::Range(a, b) => (a..=b).contains(&n),
        }
    }
}

#[derive(Debug)]
pub enum Condition {
    External(Operation),
    HpDown(i32, f32),
    TargetDirection,
    InAttackArea(Area),
    BoxArea(Area, [f32; 2]),
    Surround([i32; 8]),
    InCooltime(usize),
    SkillCooltimeCorrection { index: i32, rate: f32 },
    Query(Query),
    Random(f32, f32),
    Read(Query),
    CheckRandom(f32, f32),
    Compare(Variable, Comparison),
}

#[derive(Debug)]
pub enum Decision {
    Return(i32),
    Import(std::sync::Arc<Decision>),
    Think(Condition, Box<Decision>, Box<Decision>),
}

impl Condition {
    /// 53B9CF…53BA58 按同一生命上限比较命中前后的值，包含刚好到达阈值的情况。
    pub fn hp_down(mode: i32, threshold: f32, previous: f32, [current, maximum]: [i32; 2]) -> bool {
        let scale = |v: f32| {
            if mode == 0 && maximum != 0 {
                (f64::from(v) * 100. / f64::from(maximum)) as f32
            } else {
                v
            }
        };
        matches!(mode, 0 | 1) && scale(previous) > threshold && scale(current as f32) <= threshold
    }
}

struct Compiler<'a> {
    keys: Option<&'a [character::KeyStream]>,
    failure: Option<anyhow::Error>,
    archive: Option<(&'a crate::Archive, &'a str)>,
    values: &'a OperatingValues,
    // 首次进入文件时先登记空值，循环导入和无法编译的子树均不会被当作可执行树。
    imports: std::collections::BTreeMap<String, Option<std::sync::Arc<Decision>>>,
}

impl Compiler<'_> {
    /// 542350 → 89A300 按登记顺序取首个完全匹配的名称，找不到时返回 -1。
    fn key(&self, name: &str) -> Option<i32> {
        Some(
            self.keys?
                .iter()
                .position(|entry| entry.name == name)
                .map_or(-1, |i| i as i32),
        )
    }
    /// 53B220 → 548200 → 900150 在 MOB 所在目录的 ai/ 中按文件登记，复用同一子树。
    fn file(&mut self, path: &str, depth: usize) -> Option<std::sync::Arc<Decision>> {
        if let Some(tree) = self.imports.get(path) {
            return tree.clone();
        }
        let (pvf, _) = self.archive?;
        self.imports.insert(path.to_owned(), None);
        let entry = pvf.find(path).ok()?;
        let rows = match pvf.read_entry(entry).and_then(|raw| statements(&raw)) {
            Ok(rows) => rows,
            Err(e) => {
                self.failure = Some(e.context(path.to_owned()));
                return None;
            }
        };
        let tree = std::sync::Arc::new(self.compile(&rows, depth)?);
        self.imports.insert(path.to_owned(), Some(tree.clone()));
        Some(tree)
    }
    /// 53A0ED…53A1BD 只读取一个根节点，外层结束拼写不参与求值。
    /// 单文档校验仍检查多余语句。装档时与原入口一致，已返回到最外层后不执行文件尾部。
    fn compile(&mut self, rows: &[Declaration], depth: usize) -> Option<Decision> {
        let mut rest = rows;
        if let Some(header) = rest.first().filter(|r| r.tag == "[ai pattern]") {
            if !header.values.is_empty() {
                return None;
            }
            rest = &rest[1..];
            // 空模式没有写入分支结果，542550 初始化的两槽均为 -1。
            if let [end] = rest && end.tag == "[/ai pattern]" && end.values.is_empty() {
                return Some(Decision::Return(-1));
            }
        }
        let root = self.node(&mut rest, depth, false)?;
        if self.archive.is_some() {
            return Some(root);
        }
        rest.iter()
            .all(|d| {
                d.values.is_empty()
                    && matches!(
                        d.tag.as_str(),
                        "[/ai pattern]" | "[ai pattern]" | "[/think]"
                    )
            })
            .then_some(root)
    }
    /// 53CA70 的结构标签按子树递归读取，限制损坏脚本的嵌套深度。
    fn node(
        &mut self,
        rows: &mut &[Declaration],
        depth: usize,
        has_result: bool,
    ) -> Option<Decision> {
        use Decision::*;
        if depth >= 128 {
            return None;
        }
        let head = rows.split_off_first()?;
        if head.tag == "[return]" && head.values.len() == 1 {
            return Some(Return(head.integer(0).ok()?));
        }
        if head.tag == "[return str]" && head.values.len() == 1 {
            return Some(Return(self.key(&head.values[0])?));
        }
        if head.tag == "[import ai]" && head.values.len() == 1 {
            let (_, owner) = self.archive?;
            let path = script_path(owner, "ai", &head.values[0]).ok()?;
            return self.file(&path, depth + 1).map(Import);
        }
        if head.tag != "[think]" || !head.values.is_empty() {
            return None;
        }
        let mut test = rows.split_off_first()?;
        // 53C306…53C32E 遇到 15 号 [stat change] 再读一次变量，写入第二次的编号。
        if test.tag == "[stat change]" && test.values.is_empty() {
            test = rows.split_off_first()?;
        }
        let marker = |d: &Declaration, k: &str| (d.tag == k && d.values.is_empty()).then_some(());
        let number = |i: usize| self.values.number(test.values.get(i)?);
        let area = || Some(Area([number(1)?, number(2)?, number(3)?, number(4)?]));
        let operation = {
            use Operation::*;
            let int = |i| number(i).map(|n| n as i32);
            match (test.tag.as_str(), test.values.len()) {
                ("[my active status]", 1) => Some(MyActiveStatus(int(0)?)),
                ("[target active status]", 1) => Some(TargetActiveStatus(int(0)?)),
                ("[set friend character]", 1) => Some(SetFriendCharacter(int(0)?)),
                ("[set friend monster]", 1) => Some(SetFriendMonster(int(0)?)),
                ("[set friend object]", 1) => Some(SetFriendObject(int(0)?)),
                ("[set target monster]", 2) => Some(SetTargetMonster(int(0)?, int(1)?)),
                ("[set bound]", 4) => Some(SetBound(Area([
                    number(0)?,
                    number(1)?,
                    number(2)?,
                    number(3)?,
                ]))),
                ("[my attack]", 1) => Some(MyAttack(int(0)?)),
                ("[check use skill]", 1) => Some(CheckUseSkill(int(0)?)),
                ("[check skill on]", 1) => Some(CheckSkillOn(int(0)?)),
                ("[set party member]", 1) => Some(SetPartyMember(int(0)?)),
                ("[party member alive]", 0) => Some(PartyMemberAlive),
                ("[check item slot cooltime]", 1) => Some(CheckItemSlotCooltime(int(0)?)),
                ("[check key cooltime]", 1) => Some(CheckKeyCooltime(self.key(&test.values[0])?)),
                ("[check party buff on]", 2) => Some(CheckPartyBuffOn(int(0)?, int(1)?)),
                ("[skill cooltime correction]", 2) if self.keys.is_some() => {
                    Some(SkillCooltimeCorrection(int(0)?, number(1)?))
                }
                ("[void]", 2) if test.values[0] == "damage check()" => Some(DamageCheck(int(1)?)),
                _ => None,
            }
        };
        let condition = if let Some(op) = operation {
            Condition::External(op)
        } else if test.tag == "[my hp down]" && test.values.len() == 2 {
            Condition::HpDown(number(0)? as i32, number(1)?)
        } else if test.tag == "[check target direction]" && test.values.is_empty() {
            Condition::TargetDirection
        } else if test.tag == "[skill cooltime correction]" && test.values.len() == 2 {
            Condition::SkillCooltimeCorrection {
                index: number(0)? as i32,
                rate: number(1)?,
            }
        } else if test.tag == "[void]" {
            let name = test.values.first()?.as_str();
            match (name, test.values.len()) {
                ("is target in attack area()", 5) => Condition::InAttackArea(area()?),
                ("is target in attack area_box()", 7) => {
                    Condition::BoxArea(area()?, [number(5)?, number(6)?])
                }
                ("is target in attack area_surround()", 9) => {
                    let mut bounds = [0; 8];
                    for (i, v) in bounds.iter_mut().enumerate() {
                        *v = number(i + 1)? as i32;
                    }
                    Condition::Surround(bounds)
                }
                ("is attack action enable()", 3) => Condition::Query(Query::AttackEnabled(
                    test.integer(1).ok()?.try_into().ok()?,
                    test.integer(2).ok()?.try_into().ok()?,
                )),
                ("is the skill in cooltime()", 2) => {
                    Condition::InCooltime(test.integer(1).ok()?.try_into().ok()?)
                }
                ("check random()", 3) if number(2)? > 0. => {
                    Condition::CheckRandom(number(1)?, number(2)?)
                }
                ("get random()", 3) if number(2)? > number(1)? => {
                    Condition::Random(number(1)?, number(2)?)
                }
                ("number of in attack area()", 8) => Condition::Read(Query::Count {
                    area: area()?,
                    team: number(5)? as i32,
                    kind: number(6)? as i32,
                    index: number(7)? as i32,
                }),
                ("enemy number of in attack area()", 5) => Condition::Read(Query::Enemies(area()?)),
                ("party member number()", 1) => Condition::Read(Query::PartySize),
                _ => return None,
            }
        } else {
            let var = match test.tag.as_str() {
                "[last result]" if has_result || self.archive.is_some() => Variable::LastResult,
                "[hp]" if test.values.first()?.starts_with('%') => Variable::Health,
                "[hp]" => Variable::CurrentHp,
                "[my state]" => Variable::MyState,
                "[state]" => Variable::MyState,
                "[target state]" => Variable::TargetState,
                "[target distance]" => Variable::TargetDistance,
                "[random]" => Variable::Random,
                "[my level]" => Variable::Level,
                "[command]" => Variable::Command,
                tag => Variable::External(match tag {
                    "[mp]" if test.values.first()?.starts_with('%') => Field::Mp,
                    "[mp]" => Field::CurrentMp,
                    "[party member hp]" => Field::PartyHp,
                    "[attack success]" => Field::AttackSuccess,
                    "[hit]" => Field::Hit,
                    "[distance]" => Field::Distance,
                    "[use skill]" => Field::UseSkill,
                    "[combo]" => Field::Combo,
                    "[cube item number]" => Field::CubeItemNumber,
                    "[second type]" => Field::SecondType,
                    _ => return None,
                }),
            };
            let cmp = if matches!(
                var,
                Variable::MyState
                    | Variable::TargetState
                    | Variable::External(
                        Field::AttackSuccess | Field::Hit | Field::Distance | Field::UseSkill
                    )
            ) && test.values.len() == 1
            {
                Comparison::Equal(number(0)?)
            } else {
                let op = test.values.first()?;
                let op = if matches!(
                    var,
                    Variable::Health | Variable::External(Field::Mp | Field::PartyHp)
                ) {
                    op.strip_prefix('%')?
                } else {
                    op.as_str()
                };
                match (op, test.values.len()) {
                    ("==", 2) => Comparison::Equal(number(1)?),
                    ("<", 2) => Comparison::Less(number(1)?),
                    ("<=", 2) => Comparison::AtMost(number(1)?),
                    (">", 2) => Comparison::Greater(number(1)?),
                    (">=", 2) => Comparison::AtLeast(number(1)?),
                    ("is in range()", 3) => Comparison::Range(number(1)?, number(2)?),
                    _ => return None,
                }
            };
            Condition::Compare(var, cmp)
        };
        // 53CA8E/53CA95 明确指定子槽，顺序不固定。542550 初始化两项返回值为 -1。
        let has_result =
            has_result || matches!(&condition, Condition::Random(..) | Condition::Read(_));
        let mut branches = [None, None];
        let mut read = 0;
        loop {
            let row = rows.first()?;
            // 53CB57…53CB8B 按已读次数计数，即使两次都是真分支。错误码 2 不撤销子树，
            // 53A159 和 53CAED 的调用端均继续使用已经登记的槽。
            if self.archive.is_some() && read == 2 {
                if !row.values.is_empty() && depth != 0 {
                    return None;
                }
                rows.split_off_first()?;
                break;
            }
            let direct = row.tag == "[think]";
            let slot = match row.tag.as_str() {
                "[/think]" => {
                    marker(rows.split_off_first()?, "[/think]")?;
                    break;
                }
                "[true]" | "[false]" if row.values.is_empty() => {
                    rows.split_off_first()?;
                    usize::from(row.tag == "[true]")
                }
                // 53CAB5 读到数值而非结构标签时退出，保留此前已经登记的分支。
                "[true]" | "[false]"
                    if self.archive.is_some()
                        && row.values.len() == 1
                        && row.integer(0).is_ok() =>
                {
                    rows.split_off_first()?;
                    break;
                }
                // 53CBE1…53CC31 直接子树固定写到真槽并读取一个结束标记。
                "[think]" if self.archive.is_some() || read == 0 => 1,
                _ => return None,
            };
            if branches[slot].is_some() && self.archive.is_none() {
                return None;
            }
            // 53CAB5 对显式空分支读走结束符后经 53CBB7 返回，原始 -1 槽保持不变。
            if rows
                .first()
                .is_some_and(|r| r.tag == "[/think]" && r.values.is_empty())
            {
                rows.split_off_first()?;
                break;
            }
            let branch = self.node(rows, depth + 1, has_result)?;
            // 541FC9 和 53CB0B 的子树、返回值分开存储。542D34 先查子树。
            if !matches!(branch, Return(_)) || matches!(branches[slot], None | Some(Return(_))) {
                branches[slot] = Some(branch);
            }
            read += 1;
            if direct && self.archive.is_some() {
                let end = rows.split_off_first()?;
                if !end.values.is_empty() && depth != 0 {
                    return None;
                }
                break;
            }
        }
        if branches.iter().all(Option::is_none) {
            return None;
        }
        let [no, yes] = branches.map(|b| Box::new(b.unwrap_or(Return(-1))));
        Some(Think(condition, yes, no))
    }
}

impl Decision {
    /// 单文档校验，不允许访问外部资源。
    pub fn parse(raw: &[u8]) -> Result<Option<Self>> {
        let rows = statements(raw)?;
        Ok(Compiler {
            keys: None,
            failure: None,
            archive: None,
            values: &OperatingValues::default(),
            imports: Default::default(),
        }
        .compile(&rows, 0))
    }
    /// 由共享词表和模板根目录装入入口及其依赖。
    pub fn load(
        pvf: &crate::Archive,
        values: &OperatingValues,
        owner: &str,
        file: &str,
    ) -> Result<Option<std::sync::Arc<Self>>> {
        let mut compiler = Compiler {
            keys: None,
            failure: None,
            archive: Some((pvf, owner)),
            values,
            imports: Default::default(),
        };
        let tree = compiler.file(file, 0);
        if let Some(error) = compiler.failure {
            return Err(error);
        }
        Ok(tree)
    }
    /// 542D10 仅执行选中的一支。变量 7 在每次写入后保持到下一次写入。
    pub fn run(
        &self,
        env: Context,
        random: impl FnMut() -> u32,
        cooling: impl FnMut(usize) -> bool,
        mut query: impl FnMut(Query) -> i32,
    ) -> i32 {
        self.evaluate(env, random, cooling, |q| Some(query(q)), |_| None)
            .unwrap_or(-1)
    }

    /// 外部操作只有在所选分支才执行。缺少事件或对象时中止求值，避免错走假分支。
    pub fn evaluate(
        &self,
        env: Context,
        mut random: impl FnMut() -> u32,
        mut cooling: impl FnMut(usize) -> bool,
        mut query: impl FnMut(Query) -> Option<i32>,
        mut external: impl FnMut(Operation) -> Option<f32>,
    ) -> Option<i32> {
        let mut node = self;
        let mut last = 0.;
        loop {
            match node {
                Self::Return(n) => return Some(*n),
                Self::Import(tree) => node = tree,
                Self::Think(test, yes, no) => {
                    let result = match test {
                        // 5458E9 的目标状态 −1 表示两个目标指针都为空。53A6F6、53A887、
                        // 53AA56、53BEDE 仅让本次几何判断为假，仍执行脚本的假分支。
                        Condition::TargetDirection
                        | Condition::InAttackArea(_)
                        | Condition::BoxArea(..)
                        | Condition::Surround(_) if env.target_state == -1 => false,
                        Condition::External(op) => external(*op)? != 0.,
                        Condition::HpDown(mode, threshold) => Condition::hp_down(
                            *mode, *threshold, external(Operation::PreviousHp)?, env.hp,
                        ),
                        // 53BEED…53BF38 朝向两侧都是严格不等式。
                        Condition::TargetDirection => {
                            if env.right {
                                env.from[0] < env.to[0]
                            } else {
                                env.from[0] > env.to[0]
                            }
                        }
                        // 53B421 等函数写入变量 7 后返回真，显式的假分支仍需完整读取。
                        Condition::Read(q) => {
                            last = query(*q)? as f32;
                            true
                        }
                        Condition::Random(low, high) => {
                            last =
                                (f64::from(random() as i32) % f64::from(high - low)) as f32 + low;
                            true
                        }
                        Condition::Query(q) => query(*q)? != 0,
                        // 53BE7D 的技能修正只对 +34 为真的角色执行。怪物表 DF48A4
                        // 的 +34 指向 5FABD0，53BECD 直接返回真，不能修改怪物攻击计时。
                        Condition::SkillCooltimeCorrection { .. } => true,
                        Condition::InCooltime(i) => cooling(*i),
                        Condition::CheckRandom(a, b) => {
                            ((f64::from(random() as i32) % f64::from(*b)) as f32) < *a
                        }
                        Condition::InAttackArea(area) => area.contains(env.from, env.to, env.right),
                        // 53A870 先计算偏移原点并截断，之后再按朝向计算四边。
                        Condition::BoxArea(area, [x, y]) => {
                            let mut center = env.from;
                            center[0] = (f64::from(center[0])
                                + f64::from(if env.right { *x } else { -x }))
                                as i32;
                            center[1] = (f64::from(center[1]) + f64::from(*y)) as i32;
                            area.contains(center, env.to, env.right)
                        }
                        // 53AA40 的 X 内边界在翻转朝向后仍按负、正方向判断。
                        Condition::Surround([front, a, back, b, up, c, down, d]) => {
                            let x = i64::from(env.to[0]) - i64::from(env.from[0]);
                            let y = i64::from(env.to[1]) - i64::from(env.from[1]);
                            let axis = |v: i64, lo: i32, hi: i32| {
                                v >= -i64::from(lo) && v <= i64::from(hi)
                            };
                            (*front != 0 || *back != 0)
                                && (*up != 0 || *down != 0)
                                && axis(if env.right { x } else { -x }, *back, *front)
                                && (x <= -i64::from(*a) || x >= i64::from(*b))
                                && axis(y, *up, *down)
                                && (y <= -i64::from(*c) || y >= i64::from(*d))
                        }
                        Condition::Compare(var, cmp) => cmp.check(match var {
                            Variable::Health => {
                                (f64::from(env.hp[0] as f32) / f64::from(env.hp[1] as f32) * 100.)
                                    as f32
                            }
                            Variable::LastResult => last,
                            Variable::CurrentHp => env.hp[0] as f32,
                            Variable::MyState => env.state as f32,
                            Variable::TargetState => env.target_state as f32,
                            // 5458A5 无目标仍写入距离零，不用占位坐标计算距离。
                            Variable::TargetDistance if env.target_state == -1 => 0.,
                            Variable::TargetDistance => query(Query::TargetDistance)? as f32,
                            Variable::Random => env.random as f32,
                            Variable::Command => env.command as f32,
                            Variable::Level => env.level as f32,
                            Variable::External(field) => external(Operation::Value(*field))?,
                        }),
                    };
                    node = if result { yes } else { no };
                }
            }
        }
    }
}
