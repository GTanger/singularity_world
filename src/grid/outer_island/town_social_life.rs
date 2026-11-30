//! 城鎮活態日常、鋪戶缺口與家史羅生門交際引擎：
//! - 嚴格只從真實運行狀態（鋪倉缺料、封爐頂讓、傾頹破屋、斷橋、真實 `FamilyOral` 家傳口述與非玩家社交邊）生成話題與現場活群戲；
//! - 嚴守零玩家個資外洩（絕不將其他真人玩家之行蹤或名字洩漏於鄰里閒談）。

use serde_json::{Value, json};

use super::live_commodities::{
    APOTHECARY_HERB_SLUGS, SMITHY_FUEL_SLUGS, count_shop_stock_by_slugs,
    has_npc_shop_staff_assigned,
};
use super::live_land::house_is_ruined;
use super::mind::EvidenceTier;
use super::shop_leases::{ShopLeaseState, infer_shop_kind};
use super::types::{IslandWorldDelta, SpatialNodeDef, UnifiedMindBody, WorldStaticDoc};

fn short_label(name: &str) -> &str {
    name.split('・').next_back().unwrap_or(name)
}

fn is_clean_oral_memory(s: &str) -> bool {
    let n = s.chars().count();
    n >= 8
        && n <= 96
        && !s.contains('〔')
        && !s.contains("你只勉強")
        && !s.contains("（暗記")
        && !s.contains("（牢記")
}

/// 擷取本城鎮此刻真實存在的營生缺口、封爐頂讓、破屋流寇或斷橋現況（最多 3 條實話）。
pub fn collect_local_town_pulse_facts(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    cell_id: u32,
) -> Vec<String> {
    let mut facts = Vec::new();

    for (nid, nd) in &doc.nodes {
        if nd.cell_id != cell_id {
            continue;
        }
        if nd.kind == "shop" {
            let shop_kind = infer_shop_kind(nd);
            if let Some(lease) = delta.shop_leases.get(nid)
                && lease.state == ShopLeaseState::SealedForLease
                && lease.operator_actor_id.is_none()
            {
                facts.push(format!(
                    "{}因「{}」暫時封門掛牌頂讓，轉讓金 {} 枚銅幣",
                    short_label(&nd.name),
                    lease.seal_reason_zh,
                    lease.transfer_fee_copper.max(0)
                ));
                continue;
            }
            if shop_kind == "smithy"
                && has_npc_shop_staff_assigned(delta, nid, &["鍛鐵匠"])
                && count_shop_stock_by_slugs(delta, nid, &SMITHY_FUEL_SLUGS) == 0
            {
                facts.push(format!(
                    "{}的鍛爐剛斷了炭火，眼下正急收精煤與木炭",
                    short_label(&nd.name)
                ));
            } else if shop_kind == "apothecary"
                && has_npc_shop_staff_assigned(delta, nid, &["草藥師"])
                && count_shop_stock_by_slugs(delta, nid, &APOTHECARY_HERB_SLUGS) == 0
            {
                facts.push(format!(
                    "{}藥櫃見底了，急需從荒野採回苦艾與青草藥補倉",
                    short_label(&nd.name)
                ));
            }
        }
        if let Some(sq) = delta.live_wilds.squatters_by_node.get(nid) {
            facts.push(format!(
                "{}這陣子被{}佔著落腳，得有人出面驅逐才敢動工修屋",
                short_label(&nd.name),
                sq.foe_name_zh
            ));
        } else if nd.kind == "house_vacant" && house_is_ruined(delta, nid) {
            facts.push(format!(
                "{}年久失修塌了半邊屋瓦，待有心人清整修繕",
                short_label(&nd.name)
            ));
        }
        if facts.len() >= 3 {
            break;
        }
    }

    if facts.len() < 3
        && let Some((&bcid, _)) = delta
            .live_land
            .cells
            .iter()
            .find(|(_, cl)| cl.has_river_crossing && cl.bridge_integrity == 0)
    {
        let btitle = doc
            .cells
            .get(&bcid.to_string())
            .map_or("官道河谷", |c| c.title.as_str());
        facts.push(format!(
            "{}一帶的河橋被春汛沖斷了，重篷車過不去，鎮上遠路貨價正跟著浮動",
            btitle
        ));
    }

    facts.truncate(3);
    facts
}

/// 擷取單一居民真實的 `FamilyOral` 家傳口述與師門／手藝來歷（零捏造）。
pub fn collect_resident_lineage_facts(
    delta: &IslandWorldDelta,
    target: &UnifiedMindBody,
) -> Vec<String> {
    let mut facts = Vec::new();

    if let Some(ep) = target
        .mind
        .ltm
        .episodic
        .iter()
        .rev()
        .find(|e| e.tier == EvidenceTier::FamilyOral && is_clean_oral_memory(&e.subjective_zh))
    {
        facts.push(format!(
            "家裡老輩口傳下來的舊事：{}",
            ep.subjective_zh.trim_end_matches('。')
        ));
    }

    if !target.bound_weapon.provenance.is_empty() {
        facts.push(format!(
            "隨身這件{}的來歷是{}",
            target.bound_weapon.name, target.bound_weapon.provenance
        ));
    }

    for edge in target.mind.ltm.social.values() {
        if delta
            .actors
            .get(&edge.target_id)
            .is_some_and(|a| a.controller_id.is_some())
            || edge.target_id.starts_with("pl:")
        {
            continue;
        }
        if !edge.tie_label_zh.is_empty()
            && (edge.tie_label_zh.contains("師")
                || edge.tie_label_zh.contains("徒")
                || edge.tie_label_zh.contains("父")
                || edge.tie_label_zh.contains("母")
                || edge.tie_label_zh.contains("兄")
                || edge.tie_label_zh.contains("姊")
                || edge.tie_label_zh.contains("妹")
                || edge.tie_label_zh.contains("弟")
                || edge.tie_label_zh.contains("親"))
        {
            facts.push(format!(
                "與{}（{}）有這層牽絆：{}",
                edge.target_name,
                edge.tie_label_zh,
                if edge.notable_note_zh.is_empty() {
                    "平日逢年過節總互相照應".to_string()
                } else {
                    edge.notable_note_zh.clone()
                }
            ));
            break;
        }
    }

    facts.truncate(3);
    facts
}

/// 擷取單一居民此刻真實記掛的非玩家鄰里關係（債契、摯友或嫌隙，嚴格過濾真人玩家）。
pub fn collect_resident_people_ties_facts(
    delta: &IslandWorldDelta,
    target: &UnifiedMindBody,
) -> Vec<String> {
    let mut facts = Vec::new();

    // 1. 優先：尚未結清之真實債契／託付對象
    for c in delta.contracts.values() {
        if !matches!(c.status.as_str(), "open" | "defaulted" | "escrowed") {
            continue;
        }
        let peer_opt = if c.creditor_id == target.actor_id {
            Some((&c.debtor_id, true))
        } else if c.debtor_id == target.actor_id {
            Some((&c.creditor_id, false))
        } else {
            None
        };
        if let Some((pid, is_creditor)) = peer_opt
            && let Some(peer) = delta.actors.get(pid)
            && peer.controller_id.is_none()
            && !peer.actor_id.starts_with("pl:")
        {
            if is_creditor {
                facts.push(format!(
                    "{}還欠著一筆 {} 枚銅幣的帳目，這陣子正盯著對方何時周轉開",
                    peer.display_name, c.amount_copper
                ));
            } else {
                facts.push(format!(
                    "手頭還記著欠{}的 {} 枚銅幣，得趕緊多跑幾趟營生還清",
                    peer.display_name, c.amount_copper
                ));
            }
            break;
        }
    }

    // 2. 真實嫌隙對象（warmth <= -20）或親厚熟人（warmth >= 28）
    let mut best_rival: Option<(&str, i8, &str)> = None;
    let mut best_friend: Option<(&str, i8, &str)> = None;
    for edge in target.mind.ltm.social.values() {
        if edge.target_id.starts_with("pl:")
            || delta
                .actors
                .get(&edge.target_id)
                .is_some_and(|a| a.controller_id.is_some())
        {
            continue;
        }
        if edge.warmth <= -20 && best_rival.is_none_or(|(_, w, _)| edge.warmth < w) {
            best_rival = Some((
                edge.target_name.as_str(),
                edge.warmth,
                edge.notable_note_zh.as_str(),
            ));
        }
        if edge.warmth >= 28 && best_friend.is_none_or(|(_, w, _)| edge.warmth > w) {
            best_friend = Some((
                edge.target_name.as_str(),
                edge.warmth,
                edge.tie_label_zh.as_str(),
            ));
        }
    }
    if let Some((nm, _, note)) = best_rival {
        if note.is_empty() {
            facts.push(format!("跟街坊{}近來有些芥蒂，碰面多半沒什麼好臉色", nm));
        } else {
            facts.push(format!("對{}心裡還梗著疙瘩：{}", nm, note));
        }
    }
    if let Some((nm, _, tie)) = best_friend {
        let tie_txt = if tie.is_empty() { "交情深厚的老街坊" } else { tie };
        facts.push(format!("平日最信得過的是{}（{}），有要事常彼此照會", nm, tie_txt));
    }

    facts.truncate(3);
    facts
}

/// 回傳本城鎮此刻最迫切的一條真實可行動線索（供首頁線索條低調呈現；問題一旦解決即自動消失，絕非假任務）。
pub fn build_active_town_lead_json(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    node: &SpatialNodeDef,
) -> Option<Value> {
    if node.dungeon {
        return None;
    }
    let cell_id = node.cell_id;
    for (nid, nd) in &doc.nodes {
        if nd.cell_id != cell_id || nid == &node.id {
            continue;
        }
        if nd.kind == "shop" {
            let shop_kind = infer_shop_kind(nd);
            if let Some(lease) = delta.shop_leases.get(nid)
                && lease.state == ShopLeaseState::SealedForLease
                && lease.operator_actor_id.is_none()
            {
                return Some(json!({
                    "kind": "sealed_shop",
                    "tag": "鎮上頂讓",
                    "text": format!(
                        "【{}】因「{}」暫封掛牌頂讓（{} 銅），可前往門前查看木牌接手。",
                        short_label(&nd.name),
                        lease.seal_reason_zh,
                        lease.transfer_fee_copper.max(0)
                    ),
                    "target_node_id": nid,
                }));
            }
            if shop_kind == "smithy"
                && has_npc_shop_staff_assigned(delta, nid, &["鍛鐵匠"])
                && count_shop_stock_by_slugs(delta, nid, &SMITHY_FUEL_SLUGS) == 0
            {
                return Some(json!({
                    "kind": "cold_forge",
                    "tag": "鋪倉急缺",
                    "text": format!(
                        "【{}】鍛爐缺精煤熄火，眼下高價收購精煤與木炭。",
                        short_label(&nd.name)
                    ),
                    "target_node_id": nid,
                }));
            }
            if shop_kind == "apothecary"
                && has_npc_shop_staff_assigned(delta, nid, &["草藥師"])
                && count_shop_stock_by_slugs(delta, nid, &APOTHECARY_HERB_SLUGS) == 0
            {
                return Some(json!({
                    "kind": "herb_out",
                    "tag": "藥櫃見底",
                    "text": format!(
                        "【{}】苦艾與止血草藥見底，急收野外鮮採藥材補倉。",
                        short_label(&nd.name)
                    ),
                    "target_node_id": nid,
                }));
            }
        }
        if let Some(sq) = delta.live_wilds.squatters_by_node.get(nid) {
            return Some(json!({
                "kind": "squatter",
                "tag": "空屋異動",
                "text": format!(
                    "【{}】遭{}盤踞佔屋，驅逐後方可修繕或洽購。",
                    short_label(&nd.name),
                    sq.foe_name_zh
                ),
                "target_node_id": nid,
            }));
        }
    }
    None
}

/// 依當前對象與所在城鎮真實狀態，組裝交談抽屜的個人化活話題按鈕（只給真正有內容可聊的話題）。
pub fn build_dynamic_talk_topics_json(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    node: &SpatialNodeDef,
    other: &UnifiedMindBody,
) -> Vec<Value> {
    if other.controller_id.is_some() || other.actor_id.starts_with("pl:") {
        return Vec::new();
    }
    let mut out = Vec::new();
    if !collect_resident_lineage_facts(delta, other).is_empty() {
        out.push(json!({
            "topic": "lineage",
            "label": "問起家傳舊事與師門",
        }));
    }
    if !collect_local_town_pulse_facts(doc, delta, node.cell_id).is_empty() {
        out.push(json!({
            "topic": "town_pulse",
            "label": "打聽鎮上缺口與商情",
        }));
    }
    if !collect_resident_people_ties_facts(delta, other).is_empty() {
        out.push(json!({
            "topic": "people_ties",
            "label": "聊聊街坊熟人與記掛",
        }));
    }
    out
}

/// 依本次提問主題，將對應的真實事實前置注入 `relevant_memories_zh` 供 LLM 與確定性備援共用。
pub fn gather_topic_grounded_facts(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    node: &SpatialNodeDef,
    target: &UnifiedMindBody,
    topic: &str,
) -> Vec<String> {
    match topic {
        "lineage" => collect_resident_lineage_facts(delta, target),
        "town_pulse" => collect_local_town_pulse_facts(doc, delta, node.cell_id),
        "people_ties" => collect_resident_people_ties_facts(delta, target),
        _ => Vec::new(),
    }
}

/// 現場活群戲（幕 2c）：優先呈現本鎮真實鋪戶封爐／缺料／破屋流寇議論，或兩名街坊的家傳口述羅生門對談。
pub fn build_town_crisis_or_rashomon_vignette(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    node: &SpatialNodeDef,
    present: &[&UnifiedMindBody],
) -> Option<Value> {
    if present.len() < 2 {
        return None;
    }
    let a = present[0];
    let b = present[1];
    let atok = a.public_actor_token();
    let btok = b.public_actor_token();

    // 1. 本鎮真實營生危機（封爐頂讓／缺煤冷爐／缺藥藥堂／流寇佔屋）
    let pulse = collect_local_town_pulse_facts(doc, delta, node.cell_id);
    if let Some(first_fact) = pulse.first() {
        let text = format!(
            "{}壓低嗓音對身旁的{}說道：「你聽說沒？{}。」{}微微皺眉接話：「可不是嘛，誰要是趁這會兒搭把手或把料送過去，準能談出好條件。」",
            a.display_name, b.display_name, first_fact, b.display_name
        );
        return Some(json!({
            "id": format!("duo:town_pulse:{}:{}", atok, btok),
            "kind": "npc_duo_banter",
            "speaker": format!("{} ＆ {}", a.display_name, b.display_name),
            "text": text,
            "options": [
                { "label": format!("上前向{}打聽詳情", a.display_name), "act": "open_talk", "param": atok },
                { "label": "記下這樁鎮上缺口", "act": "intervene_vignette", "param": format!("observe_duo|{}|{}", atok, btok) }
            ]
        }));
    }

    // 2. 真實家傳口述羅生門對談（從在場居民真實 `FamilyOral` 記憶抽出，零虛構）
    if let Some((speaker, listener, ep)) = present.iter().enumerate().find_map(|(i, actor)| {
        let oral = actor.mind.ltm.episodic.iter().rev().find(|e| {
            e.tier == EvidenceTier::FamilyOral && is_clean_oral_memory(&e.subjective_zh)
        })?;
        let other = present.get((i + 1) % present.len())?;
        Some((*actor, *other, oral))
    }) {
        let stok = speaker.public_actor_token();
        let ltok = listener.public_actor_token();
        let text = format!(
            "{}與{}聊起港上舊年往事，{}正色說道：「我從小聽家裡長輩說的——{}。」{}半信半疑搖搖頭：「各家老輩說法向來不一樣，我那邊聽來的可沒這麼體面。」",
            speaker.display_name,
            listener.display_name,
            speaker.display_name,
            ep.subjective_zh.trim_end_matches('。'),
            listener.display_name
        );
        return Some(json!({
            "id": format!("duo:rashomon:{}:{}", stok, ltok),
            "kind": "npc_duo_banter",
            "speaker": format!("{} ＆ {}", speaker.display_name, listener.display_name),
            "text": text,
            "options": [
                { "label": format!("順話頭向{}細問舊事", speaker.display_name), "act": "open_talk", "param": stok },
                { "label": "在旁默默記下兩造口風", "act": "intervene_vignette", "param": format!("observe_duo|{}|{}", stok, ltok) }
            ]
        }));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::outer_island::engine::load_static_world_doc;
    use crate::grid::outer_island::mind::{SocialEvidenceSummary, SubjectiveEpisodeLtm};
    use crate::grid::outer_island::shop_leases::ShopLeaseRecord;

    #[test]
    fn town_pulse_and_dynamic_topics_reflect_real_leases_oral_history_and_ties() {
        let doc = load_static_world_doc();
        let mut delta = IslandWorldDelta::default();
        let wgh_plaza = doc
            .nodes
            .get("oi:white_gull_harbor:plaza")
            .expect("wgh plaza exists");

        // 1. 掛牌封爐頂讓 -> 必須出現在本鎮商情事實與活群戲中
        delta.shop_leases.insert(
            "oi:white_gull_harbor:bal_forge".to_string(),
            ShopLeaseRecord {
                shop_node_id: "oi:white_gull_harbor:bal_forge".to_string(),
                shop_kind: "smithy".to_string(),
                owner_actor_id: "npc:owner".to_string(),
                operator_actor_id: None,
                state: ShopLeaseState::SealedForLease,
                transfer_fee_copper: 24,
                seal_reason_zh: "精煤斷料停爐".to_string(),
                sealed_day: 5,
                ..Default::default()
            },
        );
        let facts = collect_local_town_pulse_facts(&doc, &delta, wgh_plaza.cell_id);
        assert!(
            facts.iter().any(|f| f.contains("精煤斷料停爐") && f.contains("24")),
            "sealed shop lease must surface in local town pulse, got: {:?}",
            facts
        );
        let active_lead = build_active_town_lead_json(&doc, &delta, wgh_plaza)
            .expect("sealed shop must surface as active town lead");
        assert_eq!(active_lead["kind"], "sealed_shop");
        assert!(active_lead["text"].as_str().unwrap_or("").contains("24"));
        let wgh_forge = doc
            .nodes
            .get("oi:white_gull_harbor:bal_forge")
            .expect("wgh forge exists");
        assert!(
            build_active_town_lead_json(&doc, &delta, wgh_forge).is_none(),
            "must not emit redundant town lead when player is already standing inside the target shop"
        );

        // 2. 真實 FamilyOral + 非玩家熟人關係 -> 必須解鎖 lineage / town_pulse / people_ties 三大活話題
        let mut a = UnifiedMindBody::default();
        a.actor_id = "npc:test_a".to_string();
        a.display_name = "阿海".to_string();
        a.mind.ltm.episodic.push(SubjectiveEpisodeLtm {
            event_id: "oral:1".to_string(),
            origin_day: -40,
            node_id: wgh_plaza.id.clone(),
            subject_actor_id: String::new(),
            subject_name: "白鷗港".to_string(),
            tier: EvidenceTier::FamilyOral,
            credence: 92,
            fidelity: 58,
            salience: 80,
            rehearsals: 3,
            subjective_zh: "三百年大潮夜裡，祖父靠兩條麻繩救下了半條街的鹽包".to_string(),
        });
        a.mind.ltm.social.insert(
            "npc:test_b".to_string(),
            SocialEvidenceSummary {
                target_id: "npc:test_b".to_string(),
                target_name: "老林".to_string(),
                acquainted: true,
                warmth: 42,
                tie_label_zh: "師兄".to_string(),
                notable_note_zh: "同在碼頭幫工多年".to_string(),
                ..Default::default()
            },
        );
        let mut b = UnifiedMindBody::default();
        b.actor_id = "npc:test_b".to_string();
        b.display_name = "老林".to_string();

        let topics = build_dynamic_talk_topics_json(&doc, &delta, wgh_plaza, &a);
        let keys: Vec<&str> = topics
            .iter()
            .filter_map(|t| t["topic"].as_str())
            .collect();
        assert_eq!(keys, vec!["lineage", "town_pulse", "people_ties"]);

        let lineage_facts = gather_topic_grounded_facts(&doc, &delta, wgh_plaza, &a, "lineage");
        assert!(lineage_facts.iter().any(|s| s.contains("鹽包")));

        // 3. 封爐清空後，鎮上缺口線索自動消失並退場為真實家傳口述羅生門對談
        delta.shop_leases.clear();
        assert!(
            build_active_town_lead_json(&doc, &delta, wgh_plaza).is_none(),
            "resolved town crisis must clear active town lead automatically"
        );
        let vig = build_town_crisis_or_rashomon_vignette(&doc, &delta, wgh_plaza, &[&a, &b])
            .expect("rashomon vignette should trigger when present resident has FamilyOral");
        assert!(
            vig["text"].as_str().unwrap_or("").contains("鹽包"),
            "rashomon vignette must quote real FamilyOral memory, got: {}",
            vig["text"]
        );
    }
}
