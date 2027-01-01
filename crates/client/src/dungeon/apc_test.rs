/// 接收包只匹配已有对象。发起时不能因受体有场地判定权而扫描远端主体和普通子弹。
pub(super) fn contacts(
    score: Option<&mut dnf_game::dungeon::score::Score>,
    source: &mut PlayerCharacter,
    target: &mut PlayerCharacter,
    rules: &DamageRules,
    last: &mut Option<i32>,
    stuck: &mut i32,
    direct: Option<CollisionBox>,
    received: Option<&HitPacket>,
    now: i32,
    effects: &mut Vec<dnf_game::combat::hit_effect::HitEffect>,
) -> Result<Vec<HitPacket>> {
    team_contacts([0,1],score,source,target,rules,last,stuck,direct,received,None,None,now,effects)
}
