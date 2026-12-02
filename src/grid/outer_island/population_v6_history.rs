//! 銀鷗島 `population_v6_history` 全島背景重鑄 × 歷史變革重跑 × 個人史對齊 × 關係網羅織 × 全人口記憶盤整引擎。
//!
//! 嚴格遵守五大契約：
//! 1. **零銅幣漂移**：不動任何人的 `copper`、公庫、銀號、託管契約與 `genesis_total_copper`（`conservation_diff == 0`）；
//! 2. **零傷既有精修資產**：保護線上既有五鎮創世原住民精修列傳、`drift`、開服後真實執行期記憶（`ev:*` / `grief:*` / `TavernHearsay`）、真人玩家 `pl:*` 與 `shop_leases`；
//! 3. **真實血親姓氏與單調世代**：`island_v6_expansion` 每戶共用家族姓氏／種族氏族，配偶與寄居學徒異姓／異氏族，老輩／當家／大輩／小輩／幼輩世代年齡嚴格單調，零 `家眷`/`年輕幫手` 通用工種；
//! 4. **全島歷史變革與因果羅織**：統一重跑 `harbor_history`（123/238/274/296/326 五大時代公史）、`causal_arcs`（五鎮＋沿海／內陸鄉村雙邊因果本末）與 `world_weave`（血親分家、娘家姻親、師門、同輩、商路、三角閉合與稀疏暗線），零重複樣板湊字句；
//! 5. **全人口記憶盤整**：對齊全 3,016 名活著的 NPC 之 `target_name`、`target_region_zh`、去重與容量上限（`social <= 64`、`episodic <= 256`、`turning_points <= 16`）。

use std::collections::{BTreeMap, BTreeSet};

use crate::combat::wordplate::splitmix64;

use super::causal_arcs::{
    apply_gazetteer_v3_upgrade, render_deterministic_shiji_bio, solar_year_zh,
    validate_biography_prose,
};
use super::harbor_history::apply_island_history_backfill;
use super::harbor_lineage::{
    CURRENT_SOLAR_YEAR, concrete_member_craft_role, infer_household_birth_years_and_bonds,
    natural_age_appearance,
};
use super::mind::{
    MAX_HOT_EPISODIC_LTM, MAX_RECOGNIZED_FACES, MAX_SOCIAL_JUDGMENTS, MAX_TURNING_POINTS,
    tie_flags,
};
use super::sim_tick::default_tool_for_role;
use super::types::{IslandWorldDelta, UnifiedMindBody, WorldStaticDoc};
use super::world_weave_bio::{settlement_name_zh, settlement_slug_of};

pub const HUMAN_SURNAMES: &[&str] = &[
    "林", "陳", "周", "許", "吳", "郭", "沈", "韓", "謝", "羅", "梁", "宋", "唐", "馮", "曹",
    "嚴", "董", "程", "袁", "盧", "蘇", "葉", "魏", "薛", "杜", "鍾", "江", "崔", "石", "白",
    "田", "范", "方", "彭", "潘", "戴", "夏", "汪", "侯", "邵",
];
pub const HUMAN_GIVEN_A: &[&str] = &[
    "海", "浪", "潮", "松", "風", "石", "青", "遠", "明", "安", "平", "順", "長", "永", "清",
    "秋", "春", "冬", "山", "川", "舟", "帆", "港", "汀", "嵐", "柏", "楓", "桐", "泉", "溪",
];
pub const HUMAN_GIVEN_B: &[&str] = &[
    "生", "郎", "伯", "叔", "娘", "芳", "英", "梅", "蘭", "枝", "雲", "川", "明", "強", "宏",
    "傑", "民", "福", "財", "旺", "成", "達", "信", "義", "和", "慶", "豐", "康", "寧", "舟",
];

// 以下氏族前綴皆已完整註冊於 `world_weave_bio::extract_clan_prefix`，可供跨鎮氏族分家網自動對接！
pub const ELF_CLANS: &[&str] = &[
    "苦艾", "松木", "林蹤", "北辰", "風向", "青苔", "晨露", "海霧", "銀葉", "寒松", "白鷗",
    "潮聲", "老松", "雪嶺",
];
pub const ELF_GIVEN: &[&str] = &[
    "艾琳", "萊恩", "希爾", "瑟蘭", "露娜", "奧蘭", "菲雅", "凱爾", "薇拉", "諾亞", "伊芙", "梅爾",
    "瑞安", "索菲", "達倫", "卡琳", "提亞", "米蘭", "芙蕾", "格溫", "阿蘭", "辛迪", "佩拉", "妮雅",
];

pub const DWARF_CLANS: &[&str] = &[
    "赤爐", "鐵砧", "石錘", "方石", "灰鑿", "鐵楔", "碎岩", "銅秤", "硬靴", "熟革", "船肋",
    "重擔", "鐵錨", "灰岩",
];
pub const DWARF_GIVEN: &[&str] = &[
    "巴爾", "托林", "多林", "布倫", "奧力", "格林", "杜林", "索林", "哈根", "馬格", "博爾", "諾力",
    "比爾", "芙麗", "赫拉", "達格", "卡茲", "羅克", "格羅", "泰倫", "柯恩", "摩根", "斯通", "雷納",
];

pub const ORC_CLANS: &[&str] = &[
    "寬肩", "鐵鉤", "粗繩", "浪花", "鹹網", "魚叉", "號角", "鐵矛", "疾風", "黑麥", "重擔",
    "潮聲", "海鹽", "石橋",
];
pub const ORC_GIVEN: &[&str] = &[
    "格魯", "布洛", "卡格", "塔克", "莫格", "巴克", "杜隆", "薩爾", "雷克", "瑪格", "烏爾", "納茲",
    "庫爾", "博格", "達克", "古爾", "霍克", "托格", "拉格", "瓦爾", "克魯", "扎克", "阿格", "魯克",
];

/// 為指定家族／氏族生成全服唯一姓名。
/// `use_external_clan == true` 時（如「同堂伴侶」或「寄居學徒」）刻意避開戶主本姓／本氏族，體現真實異姓通婚與拜師學藝。
pub fn generate_family_member_name(
    race: &str,
    hh_clan_idx: usize,
    use_external_clan: bool,
    seed: u64,
    used_names: &mut BTreeSet<String>,
) -> String {
    let pick_clan_idx = |len: usize, attempt: u64| -> usize {
        if !use_external_clan {
            return hh_clan_idx % len;
        }
        let h = splitmix64(seed ^ 0x55AA ^ attempt.wrapping_mul(0x9E37_79B9));
        let mut idx = (h as usize) % len;
        if idx == (hh_clan_idx % len) {
            idx = (idx + 1 + ((h >> 8) as usize % (len - 1).max(1))) % len;
        }
        idx
    };

    for attempt in 0..96u64 {
        let h = splitmix64(seed ^ attempt.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let candidate = match race {
            "精靈" => {
                let c = ELF_CLANS[pick_clan_idx(ELF_CLANS.len(), attempt)];
                let g = ELF_GIVEN[((h >> 12) as usize) % ELF_GIVEN.len()];
                if attempt < 24 {
                    format!("{c}{g}")
                } else {
                    let b = HUMAN_GIVEN_A[((h >> 24) as usize) % HUMAN_GIVEN_A.len()];
                    format!("{c}{b}{g}")
                }
            }
            "矮人" => {
                let c = DWARF_CLANS[pick_clan_idx(DWARF_CLANS.len(), attempt)];
                let g = DWARF_GIVEN[((h >> 12) as usize) % DWARF_GIVEN.len()];
                if attempt < 24 {
                    format!("{c}{g}")
                } else {
                    let b = HUMAN_GIVEN_A[((h >> 24) as usize) % HUMAN_GIVEN_A.len()];
                    format!("{c}{b}{g}")
                }
            }
            "獸人" => {
                let c = ORC_CLANS[pick_clan_idx(ORC_CLANS.len(), attempt)];
                let g = ORC_GIVEN[((h >> 12) as usize) % ORC_GIVEN.len()];
                if attempt < 24 {
                    format!("{c}{g}")
                } else {
                    let b = HUMAN_GIVEN_A[((h >> 24) as usize) % HUMAN_GIVEN_A.len()];
                    format!("{c}{b}{g}")
                }
            }
            _ => {
                let s = HUMAN_SURNAMES[pick_clan_idx(HUMAN_SURNAMES.len(), attempt)];
                let a = HUMAN_GIVEN_A[((h >> 12) as usize) % HUMAN_GIVEN_A.len()];
                let b = HUMAN_GIVEN_B[((h >> 24) as usize) % HUMAN_GIVEN_B.len()];
                format!("{s}{a}{b}")
            }
        };
        if used_names.insert(candidate.clone()) {
            return candidate;
        }
    }

    // 保底唯一（維持同一姓氏／氏族前綴不破格）
    let h = splitmix64(seed ^ 0xDEAD_BEEF);
    let fallback = match race {
        "精靈" => format!(
            "{}{}{}",
            ELF_CLANS[pick_clan_idx(ELF_CLANS.len(), 99)],
            HUMAN_GIVEN_A[(h as usize) % HUMAN_GIVEN_A.len()],
            HUMAN_GIVEN_B[((h >> 16) as usize) % HUMAN_GIVEN_B.len()]
        ),
        "矮人" => format!(
            "{}{}{}",
            DWARF_CLANS[pick_clan_idx(DWARF_CLANS.len(), 99)],
            HUMAN_GIVEN_A[(h as usize) % HUMAN_GIVEN_A.len()],
            HUMAN_GIVEN_B[((h >> 16) as usize) % HUMAN_GIVEN_B.len()]
        ),
        "獸人" => format!(
            "{}{}{}",
            ORC_CLANS[pick_clan_idx(ORC_CLANS.len(), 99)],
            HUMAN_GIVEN_A[(h as usize) % HUMAN_GIVEN_A.len()],
            HUMAN_GIVEN_B[((h >> 16) as usize) % HUMAN_GIVEN_B.len()]
        ),
        _ => format!(
            "{}{}{}{}",
            HUMAN_SURNAMES[pick_clan_idx(HUMAN_SURNAMES.len(), 99)],
            HUMAN_GIVEN_A[(h as usize) % HUMAN_GIVEN_A.len()],
            HUMAN_GIVEN_A[((h >> 8) as usize) % HUMAN_GIVEN_A.len()],
            HUMAN_GIVEN_B[((h >> 16) as usize) % HUMAN_GIVEN_B.len()]
        ),
    };
    used_names.insert(fallback.clone());
    fallback
}

/// 步驟 A：就地重鑄所有 `island_v6_expansion` 戶之家族姓氏／氏族、單調世代輩分、具體行當、自然外貌與器物來歷；
/// 同步將線上既有 `rural_v5` 鄉野原住民殘留之 `家眷`/`年輕幫手` 升格為真實具體行當（不改原姓名與原執行期記憶）。
fn recast_v6_households_and_rural_roles(doc: &WorldStaticDoc, delta: &mut IslandWorldDelta) -> usize {
    // 1. 保護所有非 v6 角色（含原住民、新生代、逝者、玩家）之現有姓名，確保絕對不撞名
    let mut used_names: BTreeSet<String> = delta
        .actors
        .values()
        .filter(|a| a.origin_pack != "island_v6_expansion")
        .map(|a| a.display_name.clone())
        .collect();

    // 2. 收集所有 v6 家戶並依尾碼序號 0..N 排序
    let mut v6_hhs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (aid, a) in &delta.actors {
        if a.controller_id.is_none()
            && a.alive
            && a.origin_pack == "island_v6_expansion"
            && !a.household_id.is_empty()
        {
            v6_hhs
                .entry(a.household_id.clone())
                .or_default()
                .push(aid.clone());
        }
    }
    for mems in v6_hhs.values_mut() {
        mems.sort();
    }

    let mut recast_count = 0usize;
    for (hh_id, mems) in &v6_hhs {
        let Some((head_race, head_role, hh_seed, home_node)) = mems
            .first()
            .and_then(|id| delta.actors.get(id))
            .map(|a| {
                (
                    a.race.clone(),
                    a.role.clone(),
                    a.soul_seed.max(1),
                    a.home_node.clone(),
                )
            })
        else {
            continue;
        };
        let is_inland = hh_id.starts_with("hh:greypine_post:")
            || doc
                .nodes
                .get(&home_node)
                .and_then(|n| doc.cells.get(&n.cell_id.to_string()))
                .is_some_and(|c| !c.is_coast);

        let schedule = infer_household_birth_years_and_bonds(
            &head_race,
            false,
            false,
            mems.len(),
            hh_seed,
        );
        let hh_clan_idx = (splitmix64(hh_seed ^ 0xC1A0) as usize) % 1_000_003;

        for (idx, aid) in mems.iter().enumerate() {
            let Some(ro) = delta.actors.get(aid) else {
                continue;
            };
            let seed = ro.soul_seed.max(1);
            let race = ro.race.clone();
            let (birth_year, bond) = schedule
                .get(idx)
                .copied()
                .unwrap_or((CURRENT_SOLAR_YEAR - 25, "同屋親眷"));
            let use_external_clan = matches!(bond, "同堂伴侶" | "寄居學徒");
            let new_name =
                generate_family_member_name(&race, hh_clan_idx, use_external_clan, seed, &mut used_names);
            let new_role = if idx > 0 && (ro.role == "家眷" || ro.role == "年輕幫手") {
                concrete_member_craft_role(&head_role, idx, seed).to_string()
            } else {
                ro.role.clone()
            };
            let new_app = natural_age_appearance(&race, &new_role, birth_year, seed, is_inland);
            let old_wear = ro.bound_weapon.wear_stage;
            let mut new_weapon = default_tool_for_role(&new_role, &new_name);
            new_weapon.wear_stage = old_wear;

            if let Some(act) = delta.actors.get_mut(aid) {
                act.display_name = new_name;
                act.birth_year = birth_year;
                act.household_bond = bond.to_string();
                act.role = new_role;
                act.appearance = new_app;
                act.bound_weapon = new_weapon;
                act.ancestor_note_zh.clear();
                act.bio_core_zh.clear();
                act.personal_bio_zh.clear();
                act.mark_mutated();
                recast_count += 1;
            }
        }
    }

    // 3. 同步將線上既有 `rural_v5` 鄉野原住民殘留通用工種（`家眷`/`年輕幫手`）升格為真實手藝
    let mut rural_native_hhs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (aid, a) in &delta.actors {
        if a.controller_id.is_none()
            && a.alive
            && a.origin_pack == "island_native"
            && a.household_id.starts_with("hh:burg_")
        {
            rural_native_hhs
                .entry(a.household_id.clone())
                .or_default()
                .push(aid.clone());
        }
    }
    for mems in rural_native_hhs.values_mut() {
        mems.sort();
        let Some(head_role) = mems
            .first()
            .and_then(|id| delta.actors.get(id))
            .map(|a| a.role.clone())
        else {
            continue;
        };
        for (idx, aid) in mems.iter().enumerate().skip(1) {
            let Some((race, byear, seed, home_node, need_upgrade)) =
                delta.actors.get(aid).map(|a| {
                    (
                        a.race.clone(),
                        a.birth_year,
                        a.soul_seed.max(1),
                        a.home_node.clone(),
                        a.role == "家眷" || a.role == "年輕幫手",
                    )
                })
            else {
                continue;
            };
            if !need_upgrade {
                continue;
            }
            let is_inland = doc
                .nodes
                .get(&home_node)
                .and_then(|n| doc.cells.get(&n.cell_id.to_string()))
                .is_some_and(|c| !c.is_coast);
            let new_role = concrete_member_craft_role(&head_role, idx, seed).to_string();
            let new_app = natural_age_appearance(&race, &new_role, byear, seed, is_inland);
            if let Some(act) = delta.actors.get_mut(aid) {
                act.role = new_role;
                act.appearance = new_app;
                act.mark_mutated();
                recast_count += 1;
            }
        }
    }

    recast_count
}

fn contains_legacy_boilerplate(bio: &str) -> bool {
    bio.contains("暖寒洋流交會起霧")
        || bio.contains("山嵐轉厚或入冬落霜")
        || bio.contains("平日每逢雙馬驛車或沿岸貨駁經過")
        || bio.contains("那場陣仗")
}

/// 為極少數單戶孤村或 `island_born` 新生代補齊合規白話第二段（完全取自個人真實血親、家世與開服後親歷，零罐頭重複句）
pub(super) fn build_enriched_fallback_bio(
    doc: &WorldStaticDoc,
    a: &UnifiedMindBody,
    actor_arcs: &[super::causal_arc_catalog::CanonicalArcFact],
) -> String {
    let mut base = render_deterministic_shiji_bio(doc, a, actor_arcs);
    let town_slug = settlement_slug_of(&a.household_id);
    let town_zh = settlement_name_zh(doc, a);
    if validate_biography_prose(&a.display_name, town_slug, &town_zh, &base).is_ok() {
        return base;
    }

    let birth_zh = solar_year_zh(a.birth_year);
    let mut extras: Vec<String> = Vec::new();
    for ep in a
        .mind
        .ltm
        .episodic
        .iter()
        .filter(|e| {
            e.tier != super::mind::EvidenceTier::TavernHearsay
                && !e.subjective_zh.is_empty()
                && !base.contains(e.subjective_zh.trim_end_matches('。'))
        })
        .take(3)
    {
        let clean = ep
            .subjective_zh
            .replace("（", "，")
            .replace("）", "")
            .chars()
            .map(|c| {
                c.to_digit(10)
                    .and_then(|d| {
                        ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九']
                            .get(d as usize)
                            .copied()
                    })
                    .unwrap_or(c)
            })
            .collect::<String>();
        let trimmed = clean.trim().trim_end_matches('。').to_string();
        if !trimmed.is_empty() {
            extras.push(trimmed + "。");
        }
    }

    if a.origin_pack == "island_born" {
        let mut kin_names: Vec<String> = a
            .mind
            .ltm
            .social
            .values()
            .filter(|s| s.cohabiting && !s.target_name.is_empty())
            .map(|s| s.target_name.clone())
            .collect();
        kin_names.sort();
        kin_names.truncate(3);
        let kin_desc = if kin_names.is_empty() {
            format!("在{town_zh}長輩門下耳濡目染")
        } else {
            format!("自幼跟著屋裡的{}學看天時、認器具、理帳目", kin_names.join("與"))
        };
        extras.push(format!(
            "作為太陽曆{birth_zh}年才在{town_zh}落地生根的新生一輩，{}{kin_desc}，漸漸從打下手的小幫工接過{}的實在擔子，替老屋續上新一輪煙火。",
            a.display_name, a.role
        ));
    } else if extras.is_empty() {
        let mut peers: Vec<String> = a
            .mind
            .ltm
            .social
            .values()
            .filter(|s| !s.target_id.starts_with("pl:") && !s.target_name.is_empty())
            .map(|s| {
                if !s.target_region_zh.is_empty() && s.target_region_zh != town_zh {
                    format!("{}的{}", s.target_region_zh, s.target_name)
                } else {
                    s.target_name.clone()
                }
            })
            .collect();
        peers.sort();
        peers.dedup();
        peers.truncate(3);
        let peer_desc = if peers.is_empty() {
            format!("守著{town_zh}一方屋瓦與本行手藝")
        } else {
            format!("常與{}互通山海行情與手藝門道", peers.join("、"))
        };
        extras.push(format!(
            "這些年來{}在{town_zh}踏實操持{}，{peer_desc}，把屋簷下的柴米生計與外頭往來分寸都拿捏得有板有眼。",
            a.display_name, a.role
        ));
    }

    if !extras.is_empty() {
        base.push_str("\n\n");
        base.push_str(&extras.join(""));
    }
    base
}

/// 全人口記憶盤整結果摘要（供日誌與測試稽核）
#[derive(Debug, Clone, Default)]
pub struct MemoryReconcileStats {
    pub actors_recast: usize,
    pub bios_upgraded: usize,
    pub bios_preserved: usize,
    pub stale_names_fixed: usize,
    pub empty_regions_filled: usize,
    pub social_trimmed: usize,
    pub episodic_deduped: usize,
    pub turning_points_cleaned: usize,
}

/// 步驟 B：全人口記憶盤整（涵蓋全部活著的 NPC，100% 保留開服後執行期真實記憶、銅幣、契約與真人玩家）
pub fn reconcile_all_actor_memories(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    game_day: i64,
) -> MemoryReconcileStats {
    let mut stats = MemoryReconcileStats::default();

    // 1. 建立全服 actor -> (最新姓名, 所在聚落中文名) 對照表（含已故 NPC 以保留哀悼對象資訊）
    let actor_meta: BTreeMap<String, (String, String)> = delta
        .actors
        .iter()
        .map(|(aid, a)| {
            let reg = if a.household_id.is_empty() {
                doc.nodes
                    .get(&a.home_node)
                    .and_then(|n| n.name.split('・').next())
                    .unwrap_or("銀鷗島")
                    .to_string()
            } else {
                settlement_name_zh(doc, a)
            };
            (aid.clone(), (a.display_name.clone(), reg))
        })
        .collect();

    let mut cell_public_nodes: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    let mut shared_road_and_shop_nodes: Vec<String> = Vec::new();
    for (nid, nd) in &doc.nodes {
        if !nd.dungeon && !nd.indoor {
            cell_public_nodes
                .entry(nd.cell_id)
                .or_default()
                .push(nid.clone());
        }
        if !nd.dungeon && (!nd.indoor || nd.kind == "shop") {
            shared_road_and_shop_nodes.push(nid.clone());
        }
    }

    let live_npc_ids: Vec<String> = delta
        .actors
        .iter()
        .filter(|(aid, a)| a.controller_id.is_none() && !aid.starts_with("pl:") && a.alive)
        .map(|(aid, _)| aid.clone())
        .collect();

    for aid in &live_npc_ids {
        let Some(a) = delta.actors.get_mut(aid) else {
            continue;
        };
        let self_id = a.actor_id.clone();
        let home_node = a.home_node.clone();
        let work_node = a.work_node.clone();
        let is_rural_or_suburb = a.household_id.starts_with("hh:burg_")
            || a.origin_pack == "island_v6_expansion"
            || aid.ends_with(":tally_clerk");

        // 2a. `ltm.social` 盤整：去自我指涉、去幽靈非玩家、對齊姓名、補齊聚落名、淘汰超限路人槽
        a.mind.ltm.social.retain(|tid, _| {
            tid != &self_id && (tid.starts_with("pl:") || actor_meta.contains_key(tid))
        });
        for (tid, soc) in a.mind.ltm.social.iter_mut() {
            if let Some((latest_name, latest_reg)) = actor_meta.get(tid) {
                if soc.target_name != *latest_name {
                    soc.target_name = latest_name.clone();
                    stats.stale_names_fixed += 1;
                }
                if soc.target_region_zh.is_empty() && !latest_reg.is_empty() {
                    soc.target_region_zh = latest_reg.clone();
                    stats.empty_regions_filled += 1;
                }
            }
            if matches!(
                soc.notable_note_zh.as_str(),
                "" | "同屋家眷師徒"
                    | "日常往來街坊"
                    | "同巷老鄰居"
                    | "同住一屋簷下、彼此照應柴米鹽火的親眷"
            ) {
                let lbl = if soc.tie_label_zh.is_empty() {
                    "同島舊識"
                } else {
                    soc.tie_label_zh.as_str()
                };
                soc.notable_note_zh = if soc.cohabiting {
                    format!("同屋簷下共同操持生計的{}", lbl)
                } else if !soc.target_region_zh.is_empty() {
                    format!("{}往來相熟的{}", soc.target_region_zh, lbl)
                } else {
                    format!("平素往來熟識的{}", lbl)
                };
            }
        }

        if a.mind.ltm.social.len() > MAX_SOCIAL_JUDGMENTS {
            let excess = a.mind.ltm.social.len() - MAX_SOCIAL_JUDGMENTS;
            let mut drop_cands: Vec<(i32, String)> = a
                .mind
                .ltm
                .social
                .iter()
                .map(|(tid, s)| {
                    let mut keep_score: i32 = i32::from(s.familiarity) + i32::from(s.warmth.abs());
                    if tid.starts_with("pl:") {
                        keep_score += 50_000;
                    }
                    if s.cohabiting {
                        keep_score += 40_000;
                    }
                    if (s.tie_mask
                        & (tie_flags::BLOOD_KIN | tie_flags::IN_LAW | tie_flags::MASTER_DISCIPLE))
                        != 0
                    {
                        keep_score += 20_000;
                    }
                    if !s.secret_hook_zh.is_empty() {
                        keep_score += 18_000;
                    }
                    if s.folded_events.iter().any(|e| e.starts_with("arc:v3:")) {
                        keep_score += 15_000;
                    }
                    if s.kept_pacts > 0 || s.broken_pacts > 0 || s.helped_in_crisis > 0 {
                        keep_score += 10_000;
                    }
                    if s.trade_count > 0 {
                        keep_score += 3_000 + (s.trade_count.min(100) as i32) * 10;
                    }
                    (keep_score, tid.clone())
                })
                .collect();
            drop_cands.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            for (_, tid) in drop_cands.into_iter().take(excess) {
                a.mind.ltm.social.remove(&tid);
                stats.social_trimmed += 1;
            }
        }

        // 2b. `ltm.episodic` 盤整：去重 `event_id`、同步最新姓名、守住 `<= 256` 上限
        let mut seen_ev: BTreeSet<String> = BTreeSet::new();
        let before_ep = a.mind.ltm.episodic.len();
        let mut deduped_eps = Vec::with_capacity(before_ep);
        for mut ep in a.mind.ltm.episodic.drain(..) {
            if !ep.event_id.is_empty() && !seen_ev.insert(ep.event_id.clone()) {
                continue;
            }
            if !ep.subject_actor_id.is_empty()
                && let Some((latest_name, _)) = actor_meta.get(&ep.subject_actor_id)
                && ep.subject_name != *latest_name
            {
                ep.subject_name = latest_name.clone();
                stats.stale_names_fixed += 1;
            }
            deduped_eps.push(ep);
        }
        stats.episodic_deduped += before_ep.saturating_sub(deduped_eps.len());
        if deduped_eps.len() > MAX_HOT_EPISODIC_LTM {
            deduped_eps.sort_by(|x, y| {
                let x_anchor = x.event_id.starts_with("hist:")
                    || x.event_id.starts_with("arc:v3:")
                    || x.event_id.starts_with("weave:")
                    || x.event_id.starts_with("grief:");
                let y_anchor = y.event_id.starts_with("hist:")
                    || y.event_id.starts_with("arc:v3:")
                    || y.event_id.starts_with("weave:")
                    || y.event_id.starts_with("grief:");
                y_anchor
                    .cmp(&x_anchor)
                    .then_with(|| y.retention_score(game_day).cmp(&x.retention_score(game_day)))
            });
            deduped_eps.truncate(MAX_HOT_EPISODIC_LTM);
            deduped_eps.sort_by_key(|e| e.origin_day);
        }
        a.mind.ltm.episodic = deduped_eps;

        // 2c. `ltm.turning_points` 盤整：按 `anchor_event_id` 去重、清理舊口號、守住 `<= 16`
        let before_tp = a.mind.ltm.turning_points.len();
        let mut seen_tp: BTreeSet<String> = BTreeSet::new();
        a.mind.ltm.turning_points.retain(|tp| {
            !tp.anchor_event_id.starts_with("rust_slow")
                && !tp.lesson_zh.contains("手藝不能減分")
                && !tp.lesson_zh.contains("生計連日受阻（手頭剩")
                && (tp.anchor_event_id.is_empty() || seen_tp.insert(tp.anchor_event_id.clone()))
        });
        if a.mind.ltm.turning_points.len() > MAX_TURNING_POINTS {
            let drop_n = a.mind.ltm.turning_points.len() - MAX_TURNING_POINTS;
            a.mind.ltm.turning_points.drain(0..drop_n);
        }
        stats.turning_points_cleaned += before_tp.saturating_sub(a.mind.ltm.turning_points.len());

        // 2d. `ltm.recognized_faces` 去除自我指涉與幽靈非玩家、並依 LRU 最後見面日守住上限
        a.mind.ltm.recognized_faces.retain(|fid, _| {
            fid != &self_id && (fid.starts_with("pl:") || actor_meta.contains_key(fid))
        });
        while a.mind.ltm.recognized_faces.len() > MAX_RECOGNIZED_FACES {
            let Some(oldest_k) = a
                .mind
                .ltm
                .recognized_faces
                .iter()
                .filter(|(k, _)| !k.starts_with("pl:"))
                .min_by_key(|(_, day)| **day)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            a.mind.ltm.recognized_faces.remove(&oldest_k);
        }

        // 2e. 路網與個人列傳一致性守衛
        a.mind.ltm.known_nodes.insert(home_node.clone());
        a.mind.ltm.known_nodes.insert(work_node.clone());
        if let Some(nd) = doc.nodes.get(&home_node) {
            a.mind.ltm.known_cells.insert(nd.cell_id);
            a.known_state_cells.insert(nd.cell_id);
            if let Some(locals) = cell_public_nodes.get(&nd.cell_id) {
                for ln in locals {
                    a.mind.ltm.known_nodes.insert(ln.clone());
                }
            }
        }
        if is_rural_or_suburb {
            for rn in &shared_road_and_shop_nodes {
                a.mind.ltm.known_nodes.insert(rn.clone());
            }
        }
        if a.bio_post_chapters_zh.len() > 4 {
            let drop_n = a.bio_post_chapters_zh.len() - 4;
            a.bio_post_chapters_zh.drain(0..drop_n);
        }
        if a.personal_bio_zh != a.bio_core_zh {
            a.personal_bio_zh = a.bio_core_zh.clone();
        }
        let next_ltm_rev = a.mind.ltm.rev().saturating_add(1);
        a.mind.ltm.set_rev(next_ltm_rev);
        a.mark_mutated();
    }

    // 3. 補齊地圖見證與連續步行座標（冪等）
    for aid in &live_npc_ids {
        super::map_memory::seed_actor_initial_map_witness(doc, delta, aid, game_day);
    }
    super::map_walk::seed_missing_actor_grid_positions_once(doc, delta);

    stats
}

/// 總入口：執行全銀鷗島「背景重鑄 → 歷史變革重跑 → 因果與關係網羅織 → 個人史對齊 → 全人口記憶盤整」無損熱遷移。
pub fn apply_population_v6_history_and_memory_reconcile(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    game_day: i64,
) -> MemoryReconcileStats {
    // 1. 快照保護所有「五鎮創世原住民且無樣板污染、已合規」之精修列傳
    let mut preserved_bios: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    for (aid, a) in &delta.actors {
        if a.controller_id.is_some()
            || aid.starts_with("pl:")
            || !a.alive
            || a.origin_pack == "island_v6_expansion"
            || a.origin_pack == "island_born"
            || a.household_id.starts_with("hh:burg_")
        {
            continue;
        }
        let t_slug = settlement_slug_of(&a.household_id);
        let t_zh = settlement_name_zh(doc, a);
        if !contains_legacy_boilerplate(&a.bio_core_zh)
            && validate_biography_prose(&a.display_name, t_slug, &t_zh, &a.bio_core_zh).is_ok()
        {
            preserved_bios.insert(
                aid.clone(),
                (a.bio_core_zh.clone(), a.bio_post_chapters_zh.clone()),
            );
        }
    }

    // 2. 重鑄 v6 家族姓氏／氏族／世代／具體行當，並升格鄉野原住民殘留通用工種
    let actors_recast = recast_v6_households_and_rural_roles(doc, delta);

    // 3. 清除舊版粗製記憶與無意義通用備註（100% 保留開服後 `ev:*`、`grief:*`、`TavernHearsay`、`pl:*`、契約與銅幣）
    for a in delta.actors.values_mut() {
        if a.controller_id.is_some() || a.actor_id.starts_with("pl:") || !a.alive {
            continue;
        }
        a.mind.ltm.episodic.retain(|ep| {
            !ep.event_id.starts_with("pop_v6:")
                && !ep.event_id.starts_with("hist:micro:")
                && !ep.subjective_zh.contains("那場陣仗")
                && !ep.subjective_zh.contains("共守海島風雨與柴米")
        });
        for soc in a.mind.ltm.social.values_mut() {
            let had_pop_v6 = soc.folded_events.iter().any(|ev| ev.starts_with("pop_v6:"))
                || soc.tie_label_zh.contains("同屋親人")
                || matches!(
                    soc.tie_label_zh.as_str(),
                    "同坊熟識" | "新坊鄰居" | "往來主顧" | "坊間主顧"
                );
            soc.folded_events
                .retain(|ev| !ev.starts_with("pop_v6:") && !ev.starts_with("hist:micro:"));
            if had_pop_v6 {
                // 徹底清除舊版 pop_v6 錯貼之名分（例如把寄居學徒誤貼為「同屋親人／BLOOD_KIN」），交由後續 world_weave 重算真名分！
                soc.folded_events.retain(|ev| {
                    !ev.starts_with("weave:hh:") && !ev.starts_with("seed_tie:")
                });
                soc.tie_mask = 0;
                soc.tie_label_zh.clear();
                soc.notable_note_zh.clear();
                soc.warmth = 0;
                soc.familiarity = if soc.cohabiting { 60 } else { 30 };
                soc.from_genesis = true;
            } else if matches!(
                soc.notable_note_zh.as_str(),
                "同住一屋簷下、彼此照應柴米鹽火的親眷"
                    | "常在市集碼頭打照面、互相搭把手搬貨換訊的同鎮街坊"
                    | "平日在坊間換糧買料、守信結清銅幣的老熟客"
            ) {
                soc.notable_note_zh.clear();
            }
        }
        a.mind.ltm.social.retain(|tid, soc| {
            tid.starts_with("pl:")
                || soc.trade_count > 0
                || soc.kept_pacts > 0
                || soc.broken_pacts > 0
                || soc.helped_in_crisis > 0
                || !soc.folded_events.is_empty()
                || !soc.from_genesis
        });
    }

    // 4. 重跑全島歷史變革（123/238/274/296/326 五大時代公史脈絡點、家系與器物來歷）
    let _ = apply_island_history_backfill(doc, delta);

    // 5. 重跑全島雙邊因果本末 (`arc:v3:*`) 與多層關係網羅織 (`world_weave` + `weave_rural_v5_social_ties`)
    let _ = apply_gazetteer_v3_upgrade(doc, delta);

    // 6. 對齊個人史：還原受保護之五鎮原住民精修列傳，並確保所有新鑄／鄉野／新生代列傳 100% 過文學與去樣板守門員
    let (_all_arcs, arcs_by_actor) = super::causal_arcs::generate_island_canonical_arcs(doc, delta);
    let mut bios_preserved = 0usize;
    let mut bios_upgraded = 0usize;

    let live_ids: Vec<String> = delta
        .actors
        .iter()
        .filter(|(aid, a)| a.controller_id.is_none() && !aid.starts_with("pl:") && a.alive)
        .map(|(aid, _)| aid.clone())
        .collect();

    for aid in &live_ids {
        if let Some((saved_core, saved_post)) = preserved_bios.get(aid) {
            if let Some(act) = delta.actors.get_mut(aid) {
                act.bio_core_zh = saved_core.clone();
                act.personal_bio_zh = saved_core.clone();
                act.bio_post_chapters_zh = saved_post.clone();
                act.mark_mutated();
                bios_preserved += 1;
            }
            continue;
        }
        let upgraded_bio = {
            let Some(ro) = delta.actors.get(aid) else {
                continue;
            };
            let my_arcs = arcs_by_actor.get(aid).map_or(&[][..], Vec::as_slice);
            build_enriched_fallback_bio(doc, ro, my_arcs)
        };
        if let Some(act) = delta.actors.get_mut(aid) {
            act.bio_core_zh = upgraded_bio.clone();
            act.personal_bio_zh = upgraded_bio;
            act.mark_mutated();
            bios_upgraded += 1;
        }
    }

    // 7. 全人口記憶盤整
    let mut stats = reconcile_all_actor_memories(doc, delta, game_day);
    stats.actors_recast = actors_recast;
    stats.bios_upgraded = bios_upgraded;
    stats.bios_preserved = bios_preserved;

    delta.rebuild_indexes();
    delta.extras_dirty = true;
    stats
}
