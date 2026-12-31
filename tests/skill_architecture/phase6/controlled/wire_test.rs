/// 将前两轮每份命中实录的 13h 送到同一原 H 控制席。保留原角色、装备、房间、位置和时刻，
/// 唯一变化是 13h 的随机字段。实际的 14h 必须等于各自那一场的完整回包。
#[test]
fn phase6_followup_h_wire() -> Result<()> {
    let base = std::path::PathBuf::from(std::env::var("PHASE6_CAPTURE")?);
    let read = |path: &str| -> Result<Value> {
        Ok(serde_json::from_slice(&std::fs::read(
            base.join(path).join("session.json"),
        )?)?)
    };
    let data = read("live/h-before")?;
    let packets = |d: &Value, opcode: u16| -> Result<Vec<Vec<u8>>> {
        d["packets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r[0].as_i64().unwrap() >= 0 && r[4] == opcode && r[7] == false)
            .map(body)
            .collect()
    };
    let frames = data["frames"].as_array().unwrap();
    let first = &frames[0][1];
    let actor: u16 = serde_json::from_value(first[0]["others"][0]["actor"].clone())?;
    let master: u16 = serde_json::from_value(first[1]["others"][0]["actor"].clone())?;
    let (a, mut room, _, mut team) =
        map_fixture(serde_json::from_value(first[1]["map_index"].clone())?, 1)?;
    team.members = [Some(master), Some(actor), None, None];
    room.start = serde_json::from_value(first[1]["start"].clone())?;
    let maps = MapCatalog::load(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let catalog = Catalog::load_runtime(&a)?;
    let mut states = vec![];
    for b in packets(&data, SET_STATE)? {
        let p = SetStatePacket::decode_body(&b)?;
        if [p.network_id, p.object_id] == [0x111, actor] && p.state == 10 {
            states.push(p);
        }
    }
    let objects = packets(&data, CREATE_PASSIVE_OBJECT)?;
    assert_eq!((states.len(), objects.len()), (2, 3));
    let times: Vec<_> = data["packets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r[7] == false && r[4] == HIT)
        .map(|r| r[0].as_i64().unwrap())
        .collect();
    let initial = packets(&data, HIT)?;
    assert_eq!((initial.len(), times.len()), (2, 2));
    let mut seen = 0;
    for (batch, prefix) in [("net-2", ""), ("net-3", "all-")] {
        for seed in ["before", "after"] {
            for version in ["before", "after"] {
                let path = format!("controlled/{batch}/{prefix}{seed}-before-{version}");
                let capture = read(&path)?;
                let hits = packets(&capture, HIT)?;
                let replies = packets(&capture, dnf_protocol::peer::HP_DAMAGE)?;
                assert_eq!((hits.len(), replies.len()), (2, 2));
                for i in 0..2 {
                    let hit = HitPacket::decode_body(&hits[i])?;
                    let mut reference = HitPacket::decode_body(&initial[i])?;
                    reference.random_seed = hit.random_seed;
                    assert_eq!(reference.encode_body(), hits[i]);
                    let frame = &frames.iter().find(|r| r[0] == times[i]).unwrap()[1][1];
                    let pos: [i32; 3] = serde_json::from_value(frame["position"].clone())?;
                    let target = frame["battle"]["monsters"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|m| m["identity"] == serde_json::json!(hit.target))
                        .unwrap();
                    let mut p = load_seat(
                        &a,
                        &catalog,
                        &rules,
                        pos,
                        [0x111, actor],
                        &states,
                        Gear::DefaultWeapon,
                    )?;
                    p.runtime.resources.statuses.room_seed = room.start.map_random_seed;
                    for b in &objects {
                        assert!(p.receive_mage_moving(
                            PassiveObjectPacket::<ParticleMovement>::decode_particle(b)?,
                            1,
                            0
                        )?);
                    }
                    for age in (40..=(times[i] - times[0]) as i32).step_by(40) {
                        p.runtime.resources.now_ms = age;
                        p.objects.advance(age, pos, true)?;
                    }
                    let mut host = Battle::load(&a, &maps, &room, false, 0)?;
                    host.install_control(master, Some(team.clone()), 0);
                    let index = host
                        .monsters
                        .iter()
                        .position(|m| m.identity() == hit.target)
                        .unwrap();
                    let m = &mut host.monsters[index];
                    m.position = serde_json::from_value(target["position"].clone())?;
                    m.set_master(Some(master), 0);
                    m.animation.advance(0)?;
                    assert!(host.receive_hit(&mut p, hit.clone())?);
                    let reports = host.monsters[index].take_damage_reports();
                    assert_eq!(reports.len(), 1);
                    assert_eq!(reports[0].message().body, replies[i]);
                    println!(
                        "PROBE wire {path} {} {} {}",
                        times[i], hit.random_seed, reports[0].damage
                    );
                    seen += 1;
                }
            }
        }
    }
    assert_eq!(seen, 16);
    Ok(())
}
