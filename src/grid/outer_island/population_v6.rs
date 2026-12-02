//! 銀鷗島 `population_v6` 3,000 人真實物理聚落擴編與 PostgreSQL 零停機冪等熱遷移。
//!
//! 嚴守四條不變量：
//! 1. **絕不破壞既有資產**：保留線上既有 994 名居民（含精修列傳、記憶、`drift`）、真人玩家 `pl:*` 與 `shop_leases` 歷史；
//! 2. **空間合乎物理正典（`wm_42d1e6bf8e7c4b0d`）**：白鷗港牆內 2.32 ha 零增塞，新增 516 人全數入駐南門外關廂與東灣外港船塢；
//!    五鎮（含關廂）承載 ~80.8% 人口，29 鄉村承載 ~19.2%，荒野疫區維持低人煙；
//! 3. **全真實獨立靈魂**：每位新居民具備獨特姓名、四族自然權重、同戶血親雙向記憶、跨戶同業熟人網、史記體列傳（100% 通過 `validate_biography_prose`）與實體工位；
//! 4. **總幣量 $M$ 等比擴張且 `conservation_diff == 0`**：新居民初始盤纏 ＋ 市政公庫與銀號擴充準備金全數精確計入 `delta.genesis_total_copper`。

use std::collections::{BTreeMap, BTreeSet};

use crate::combat::wordplate::splitmix64;

use super::economy_valves::town_tavern_larder_cap;
use super::harbor_lineage::CURRENT_SOLAR_YEAR;
use super::household_economy::{
    count_box_home_rations_only, find_town_tavern_and_keeper, make_home_ration,
};
use super::mind::CognitiveMind;
use super::movement::add_carry_item;
use super::population_v6_history::generate_family_member_name;
use super::population_v6_nodes::{
    CORE_EXPANSION_DISTRICTS, RURAL_EXPANSION_HOUSES_PER_BURG,
    any_town_relocated_inner_alley_for_house, coastal_town_relocated_inner_alley_for_house,
    wgh_relocated_inner_alley_for_house,
};
use super::sim_tick::default_tool_for_role;
use super::supply_transfer::town_safe_ration_reserve;
use super::types::{IslandWorldDelta, UnifiedMindBody, WorldStaticDoc};
use super::world_weave_bio::racial_adult_age;

pub const POPULATION_V6_TARGET_NEW_ACTORS: usize = 2_006;
pub const POPULATION_V6_TREASURY_INJECTION: i64 = 56_000;
pub const POPULATION_V6_SILVER_BANK_INJECTION: i64 = 34_000;

fn pick_race(town_slug: &str, h_hash: u64) -> &'static str {
    let r = (h_hash % 100) as u8;
    match town_slug {
        "gull_tail_port" => {
            if r < 60 {
                "人類"
            } else if r < 76 {
                "獸人"
            } else if r < 89 {
                "精靈"
            } else {
                "矮人"
            }
        }
        "greypine_post" => {
            if r < 48 {
                "人類"
            } else if r < 74 {
                "精靈"
            } else if r < 89 {
                "矮人"
            } else {
                "獸人"
            }
        }
        "white_gull_harbor" => {
            if r < 52 {
                "人類"
            } else if r < 70 {
                "矮人"
            } else if r < 86 {
                "獸人"
            } else {
                "精靈"
            }
        }
        _ => {
            if r < 56 {
                "人類"
            } else if r < 72 {
                "精靈"
            } else if r < 86 {
                "矮人"
            } else {
                "獸人"
            }
        }
    }
}

/// 依據點特色與戶內成員序位（0=戶主、1=成丁副業、2=壯丁、3=年輕幫手、4=工匠/漁農、5=家眷）分配物理合理工種。
fn pick_role_for_member(
    town_slug: &str,
    street_slug: &str,
    house_idx: usize,
    member_idx: usize,
    resource_slug: &str,
) -> &'static str {
    if member_idx == 5 {
        return "家眷";
    }
    if member_idx == 3 {
        return "年輕幫手";
    }
    if town_slug.starts_with("burg_") {
        return match member_idx {
            0 => match resource_slug {
                "wheat_grain" | "dairy_cheese" => "農戶",
                "shellfish_meat" | "salt_fish_barrel" | "fresh_fish_basket" => "漁戶",
                "beast_tallow" => "獵戶",
                "herb_bundle" | "quarantine_wormwood" => "草藥師",
                "timber_log" | "charcoal_sack" => "木匠",
                "iron_ore" | "black_coal" | "quarry_stone" => "石工",
                _ => {
                    if house_idx % 2 == 0 {
                        "農戶"
                    } else {
                        "漁戶"
                    }
                }
            },
            1 => {
                if matches!(
                    resource_slug,
                    "wheat_grain" | "dairy_cheese" | "beast_tallow"
                ) {
                    "農戶"
                } else if matches!(
                    resource_slug,
                    "shellfish_meat" | "salt_fish_barrel" | "fresh_fish_basket"
                ) {
                    "漁戶"
                } else if house_idx % 3 == 0 {
                    "獵戶"
                } else {
                    "農戶"
                }
            }
            _ => "家眷",
        };
    }

    match (town_slug, street_slug, member_idx) {
        ("white_gull_harbor", "salt_kiln_ln", 0 | 1) => "漁戶",
        ("white_gull_harbor", "salt_kiln_ln", 2) => "鹽漬漁戶",
        ("white_gull_harbor", "outer_shipyard_ln", 0) => {
            if house_idx % 3 == 0 {
                "漁戶"
            } else {
                "木匠"
            }
        }
        ("white_gull_harbor", "outer_shipyard_ln", 1) => "碼頭苦力",
        ("white_gull_harbor", "outer_shipyard_ln", 2) => "扛包理艙手",
        ("white_gull_harbor", "wagon_wright_ln", 0) => {
            if house_idx % 3 == 0 {
                "農戶"
            } else {
                "木匠"
            }
        }
        ("white_gull_harbor", "wagon_wright_ln", 1) => "鍛鐵匠",
        ("white_gull_harbor", "wagon_wright_ln", 2) => "碼頭苦力",
        ("white_gull_harbor", _, 0) => match house_idx % 4 {
            0 => "漁戶",
            1 => "農戶",
            2 => "石工",
            _ => "皮匠",
        },
        ("white_gull_harbor", _, 1) => match house_idx % 3 {
            0 => "漁戶",
            1 => "巡城衛兵",
            _ => "草藥師",
        },
        ("white_gull_harbor", _, 2) => "跑街送貨手",

        ("gull_tail_port", _, 0 | 1) => "漁戶",
        ("gull_tail_port", "hull_repair_ln", 2) => "木匠",
        ("gull_tail_port", _, 2) => {
            if house_idx % 2 == 0 {
                "鹽漬漁戶"
            } else {
                "碼頭苦力"
            }
        }

        ("west_strait_ferry", _, 0) => {
            if house_idx % 2 == 0 {
                "漁戶"
            } else {
                "農戶"
            }
        }
        ("west_strait_ferry", _, 1) => {
            if house_idx % 3 == 0 {
                "漁戶"
            } else {
                "扛包理艙手"
            }
        }
        ("west_strait_ferry", _, 2) => match house_idx % 3 {
            0 => "木匠",
            1 => "石工",
            _ => "理貨記籌手",
        },

        ("greypine_post", _, 0) => {
            if house_idx % 2 == 0 {
                "農戶"
            } else {
                "獵戶"
            }
        }
        ("greypine_post", _, 1) => match house_idx % 3 {
            0 => "農戶",
            1 => "木匠",
            _ => "草藥師",
        },
        ("greypine_post", _, 2) => {
            if house_idx % 2 == 0 {
                "石工"
            } else {
                "巡城衛兵"
            }
        }

        ("north_cape_beacon", _, 0 | 1) => "漁戶",
        ("north_cape_beacon", _, 2) => match house_idx % 3 {
            0 => "石工",
            1 => "觀星領航員",
            _ => "木匠",
        },

        (_, _, 4) => match house_idx % 4 {
            0 => "漁戶",
            1 => "農戶",
            2 => "草藥師",
            _ => "皮匠",
        },
        _ => "漁戶",
    }
}

fn initial_copper_for_role(role: &str, member_idx: usize) -> i64 {
    if member_idx == 5 {
        return 30;
    }
    if member_idx == 3 {
        return 42;
    }
    match role {
        "鍛鐵匠" | "草藥師" | "木匠" | "皮匠" => 96,
        "漁戶" | "鹽漬漁戶" | "農戶" | "獵戶" => 84,
        "石工" | "巡城衛兵" | "觀星領航員" => 78,
        "碼頭苦力" | "扛包理艙手" | "跑街送貨手" | "理貨記籌手" => 68,
        _ => 64,
    }
}

fn work_node_for_new_actor(
    doc: &WorldStaticDoc,
    town_slug: &str,
    street_id: &str,
    role: &str,
) -> String {
    if town_slug.starts_with("burg_") {
        return street_id.to_string();
    }
    let preferred = match role {
        "鍛鐵匠" => format!("oi:{town_slug}:bal_forge"),
        "草藥師" => format!("oi:{town_slug}:herb_hall"),
        "碼頭苦力" | "扛包理艙手" | "理貨記籌手" | "漁戶" | "鹽漬漁戶" => {
            let dk = format!("oi:{town_slug}:dock");
            if doc.nodes.contains_key(&dk) {
                dk
            } else {
                street_id.to_string()
            }
        }
        "巡城衛兵" => format!("oi:{town_slug}:south_gate"),
        _ => street_id.to_string(),
    };
    if doc.nodes.contains_key(&preferred) {
        preferred
    } else {
        street_id.to_string()
    }
}

fn languages_for_race(race: &str) -> BTreeMap<String, u8> {
    let mut langs = BTreeMap::new();
    langs.insert("common".to_string(), 90);
    match race {
        "精靈" => {
            langs.insert("elvish".to_string(), 92);
        }
        "矮人" => {
            langs.insert("dwarvish".to_string(), 92);
        }
        "獸人" => {
            langs.insert("orcish".to_string(), 90);
        }
        _ => {}
    }
    langs
}

fn pick_birth_year(race: &str, member_idx: usize, seed: u64) -> i16 {
    let adult = racial_adult_age(race);
    let age = match member_idx {
        0 => adult + 14 + (seed % 18) as i16,
        1 => adult + 10 + (seed % 16) as i16,
        2 => adult + 4 + (seed % 12) as i16,
        3 => adult + (seed % 6) as i16,
        4 => adult + 8 + (seed % 14) as i16,
        _ => adult + 6 + (seed % 20) as i16,
    };
    (CURRENT_SOLAR_YEAR - age).max(1)
}

/// 執行銀鷗島 `population_v6` 冪等擴編（既有 994 人 ＋ 新增 2,006 名真實全活居民 ＝ 精確 3,000 人）。
///
/// 嚴守 `conservation_diff == 0`：所有新增隨身銅幣與市政／銀號擴充準備金皆同步記入 `delta.genesis_total_copper`。
pub fn apply_population_v6_upgrade(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    game_day: i64,
    is_night: bool,
) -> usize {
    // 冪等總量守衛：若全島已完成 population_v6 擴編（已存在 >= 2,006 名 v6 居民），直接返回 0
    let existing_v6 = delta
        .actors
        .values()
        .filter(|a| a.origin_pack == "island_v6_expansion")
        .count();
    if existing_v6 >= POPULATION_V6_TARGET_NEW_ACTORS {
        return 0;
    }

    // 收集既有已使用名稱與靈魂種子
    let mut used_names: BTreeSet<String> = delta
        .actors
        .values()
        .map(|a| a.display_name.clone())
        .collect();
    let mut used_seeds: BTreeSet<u64> = delta.actors.values().map(|a| a.soul_seed).collect();

    let mut cell_public_nodes: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for (nid, nd) in &doc.nodes {
        if !nd.dungeon && !nd.indoor {
            cell_public_nodes
                .entry(nd.cell_id)
                .or_default()
                .push(nid.clone());
        }
    }

    let mut spawned = 0usize;
    let mut added_resident_copper: i64 = 0;
    let mut seq: u64 = 0;

    // A. 五大核心城鎮擴建坊巷（白鷗港全在牆外關廂，總計 291 戶 × 6 口 = 1,746 人）
    for spec in CORE_EXPANSION_DISTRICTS {
        let street_id = format!("oi:{}:{}", spec.town_slug, spec.street_slug);
        if !doc.nodes.contains_key(&street_id) {
            continue;
        }
        let locals = cell_public_nodes
            .get(&spec.cell_id)
            .map_or(&[][..], Vec::as_slice);

        for h_idx in 1..=spec.house_count {
            let house_id = format!("oi:{}:{}_{h_idx:02}", spec.town_slug, spec.house_prefix);
            if !doc.nodes.contains_key(&house_id) {
                continue;
            }
            let effective_street_id = any_town_relocated_inner_alley_for_house(&house_id)
                .map(|(inner_st, _, _)| inner_st)
                .unwrap_or(street_id.as_str());
            let hh_id = format!("hh:{}:v6_{}_{h_idx:02}", spec.town_slug, spec.house_prefix);
            let hh_hash = splitmix64(
                0x6000_0000_0000_0000u64 ^ ((spec.cell_id as u64) << 20) ^ (seq.wrapping_mul(131)),
            );
            let race = pick_race(spec.town_slug, hh_hash);
            let hh_clan_idx = (hh_hash as usize) % 1_000_003;

            for m_idx in 0..spec.members_per_house {
                seq += 1;
                let aid = format!(
                    "res:{}:v6_{}_{h_idx:02}_{m_idx}",
                    spec.town_slug, spec.house_prefix
                );
                if delta.actors.contains_key(&aid) {
                    continue;
                }
                let mut seed = 6_000_000_000u64 + seq * 7919;
                while !used_seeds.insert(seed) {
                    seed = seed.wrapping_add(1);
                }
                let role = pick_role_for_member(
                    spec.town_slug,
                    spec.street_slug,
                    h_idx,
                    m_idx,
                    "",
                );
                let name = generate_family_member_name(
                    race,
                    hh_clan_idx,
                    m_idx == 1,
                    seed,
                    &mut used_names,
                );
                let work_node =
                    work_node_for_new_actor(doc, spec.town_slug, effective_street_id, role);
                let start_node = if is_night || m_idx == 5 {
                    house_id.clone()
                } else {
                    effective_street_id.to_string()
                };
                let init_copper = initial_copper_for_role(role, m_idx);

                let mut mind = CognitiveMind::default();
                mind.seed_local_map_knowledge(
                    &house_id,
                    &work_node,
                    spec.cell_id,
                    locals.iter().map(String::as_str),
                );
                mind.record_footstep(&start_node, spec.cell_id);

                let mut known_state = BTreeSet::new();
                known_state.insert(spec.cell_id);
                let mut explored = BTreeSet::new();
                explored.insert("larder_seeded_v1".to_string());

                let mut inn_lockers = BTreeMap::new();
                if m_idx == 0 {
                    let mut rations = Vec::new();
                    add_carry_item(&mut rations, make_home_ration(6));
                    inn_lockers.insert(house_id.clone(), rations);
                }

                let actor = UnifiedMindBody {
                    actor_id: aid.clone(),
                    controller_id: None,
                    soul_seed: seed,
                    rev: 1,
                    alive: true,
                    setup_done: true,
                    display_name: name.clone(),
                    race: race.to_string(),
                    role: role.to_string(),
                    appearance: format!("常年在海島坊巷從事{}營生", role),
                    origin_pack: "island_v6_expansion".to_string(),
                    household_id: hh_id.clone(),
                    birth_year: pick_birth_year(race, m_idx, seed),
                    household_bond: if m_idx == 0 {
                        "一家之主".to_string()
                    } else if m_idx == 5 {
                        "家中眷屬".to_string()
                    } else {
                        "同戶親族".to_string()
                    },
                    home_node: house_id.clone(),
                    work_node,
                    node_id: start_node,
                    copper: init_copper,
                    bound_weapon: default_tool_for_role(role, &name),
                    inn_lockers,
                    languages: languages_for_race(race),
                    known_state_cells: known_state,
                    explored_windows: explored,
                    mind: mind.into(),
                    dirty: true,
                    flushed_rev: 0,
                    flushed_ltm_rev: 0,
                    flushed_copper: i64::MIN,
                    ..UnifiedMindBody::default()
                };
                delta.upsert_actor(actor);
                added_resident_copper += init_copper;
                spawned += 1;
            }
        }
    }

    // B. 29 座鄉野村集農漁礦舍（87 戶，合計精確 260 人 → 1,746 + 260 = 2,006 人）
    let mut burg_squares: Vec<(String, u32)> = doc
        .nodes
        .iter()
        .filter_map(|(nid, nd)| {
            if nid.starts_with("oi:burg_") && nid.ends_with(":yard") && !nd.indoor && !nd.dungeon {
                Some((nid.clone(), nd.cell_id))
            } else {
                None
            }
        })
        .collect();
    burg_squares.sort_by(|a, b| a.0.cmp(&b.0));

    let existing_rural_v6 = delta
        .actors
        .keys()
        .filter(|id| id.contains(":v6_stead_"))
        .count();
    let rural_quota = 260usize.saturating_sub(existing_rural_v6);
    let mut rural_spawned = 0usize;

    for (sq_id, cid) in burg_squares {
        if rural_spawned >= rural_quota {
            break;
        }
        let Some(burg_slug) = sq_id.split(':').nth(1).map(str::to_string) else {
            continue;
        };
        let res_slug = doc
            .cells
            .get(&cid.to_string())
            .map_or("wheat_grain", |c| c.resource_slug.as_str());
        let locals = cell_public_nodes.get(&cid).map_or(&[][..], Vec::as_slice);

        for h_idx in 1..=RURAL_EXPANSION_HOUSES_PER_BURG {
            if rural_spawned >= rural_quota {
                break;
            }
            let house_id = format!("oi:{burg_slug}:v6_stead_{h_idx:02}");
            if !doc.nodes.contains_key(&house_id) {
                continue;
            }
            let hh_id = format!("hh:{burg_slug}:v6_stead_{h_idx:02}");
            let hh_hash = splitmix64(0x7000_0000_0000_0000u64 ^ ((cid as u64) << 16) ^ seq);
            let race = pick_race(&burg_slug, hh_hash);
            let hh_clan_idx = (hh_hash as usize) % 1_000_003;
            let count_this_house = 3usize.min(rural_quota - rural_spawned);

            for m_idx in 0..count_this_house {
                seq += 1;
                let aid = format!("res:{burg_slug}:v6_stead_{h_idx:02}_{m_idx}");
                if delta.actors.contains_key(&aid) {
                    continue;
                }
                let mut seed = 6_500_000_000u64 + seq * 7919;
                while !used_seeds.insert(seed) {
                    seed = seed.wrapping_add(1);
                }
                let role = pick_role_for_member(&burg_slug, "square", h_idx, m_idx, res_slug);
                let name = generate_family_member_name(
                    race,
                    hh_clan_idx,
                    m_idx == 1,
                    seed,
                    &mut used_names,
                );
                let start_node = if is_night || m_idx == 2 {
                    house_id.clone()
                } else {
                    sq_id.clone()
                };
                let init_copper = initial_copper_for_role(role, m_idx);

                let mut mind = CognitiveMind::default();
                mind.seed_local_map_knowledge(
                    &house_id,
                    &sq_id,
                    cid,
                    locals.iter().map(String::as_str),
                );
                mind.record_footstep(&start_node, cid);

                let mut known_state = BTreeSet::new();
                known_state.insert(cid);
                let mut explored = BTreeSet::new();
                explored.insert("larder_seeded_v1".to_string());

                let mut inn_lockers = BTreeMap::new();
                if m_idx == 0 {
                    let mut rations = Vec::new();
                    add_carry_item(&mut rations, make_home_ration(6));
                    inn_lockers.insert(house_id.clone(), rations);
                }

                let actor = UnifiedMindBody {
                    actor_id: aid.clone(),
                    controller_id: None,
                    soul_seed: seed,
                    rev: 1,
                    alive: true,
                    setup_done: true,
                    display_name: name.clone(),
                    race: race.to_string(),
                    role: role.to_string(),
                    appearance: format!("扎根鄉野村塢的{}", role),
                    origin_pack: "island_v6_expansion".to_string(),
                    household_id: hh_id.clone(),
                    birth_year: pick_birth_year(race, m_idx, seed),
                    household_bond: if m_idx == 0 {
                        "一家之主".to_string()
                    } else {
                        "同戶親族".to_string()
                    },
                    home_node: house_id.clone(),
                    work_node: sq_id.clone(),
                    node_id: start_node,
                    copper: init_copper,
                    bound_weapon: default_tool_for_role(role, &name),
                    inn_lockers,
                    languages: languages_for_race(race),
                    known_state_cells: known_state,
                    explored_windows: explored,
                    mind: mind.into(),
                    dirty: true,
                    flushed_rev: 0,
                    flushed_ltm_rev: 0,
                    flushed_copper: i64::MIN,
                    ..UnifiedMindBody::default()
                };
                delta.upsert_actor(actor);
                added_resident_copper += init_copper;
                spawned += 1;
                rural_spawned += 1;
            }
        }
    }

    if spawned == 0 {
        return 0;
    }

    // C. 比例擴充總幣量 M（新居民初始盤纏 ＋ 公庫與銀號營運準備金）並嚴守 conservation_diff == 0
    delta.municipal_treasury_copper += POPULATION_V6_TREASURY_INJECTION;
    delta.silver_bank_reserve_copper += POPULATION_V6_SILVER_BANK_INJECTION;
    delta.genesis_total_copper +=
        added_resident_copper + POPULATION_V6_TREASURY_INJECTION + POPULATION_V6_SILVER_BANK_INJECTION;

    // D. 全島背景重鑄 × 歷史變革重跑 × 因果本末與關係網羅織 × 個人史對齊 × 全人口記憶盤整
    let _stats = super::population_v6_history::apply_population_v6_history_and_memory_reconcile(
        doc, delta, game_day,
    );

    // E. 依新人口水位替五鎮酒館補足開埠週轉儲糧（防止擴編當日酒館仍停留在舊 1,000 人存量瞬間被吃穿）
    for c in doc.cells.values() {
        if c.kind != "settlement" {
            continue;
        }
        let target_stock = town_safe_ration_reserve(doc, delta, c.cell_id)
            .min(town_tavern_larder_cap(doc, delta, c.cell_id));
        if let (Some(tav_nid), Some(keeper_id)) = find_town_tavern_and_keeper(doc, delta, c.cell_id)
            && let Some(ik) = delta.actors.get_mut(&keeper_id)
        {
            let cur = count_box_home_rations_only(ik, &tav_nid);
            if cur < target_stock {
                let add_n = target_stock - cur;
                let tv = ik.inn_lockers.entry(tav_nid).or_default();
                add_carry_item(tv, make_home_ration(add_n));
                ik.mark_mutated();
            }
        }
    }

    delta.rebuild_indexes();
    delta.extras_dirty = true;
    spawned
}

fn is_wgh_outer_suburb_street(nid: &str) -> bool {
    matches!(
        nid,
        "oi:white_gull_harbor:south_suburb_st"
            | "oi:white_gull_harbor:wagon_wright_ln"
            | "oi:white_gull_harbor:outer_shipyard_ln"
            | "oi:white_gull_harbor:salt_kiln_ln"
    )
}

/// 冪等線上熱遷移（`wgh_infill_v1`）：將白鷗港南門外 44 戶（264 人）正式遷入石牆內十條老巷，
/// 同步更新其工作節點、城內路徑記憶、家世註記與人物列傳，零銅幣漂移且完整保留既有物件與人際關係。
pub fn apply_wgh_inner_infill_v1_upgrade(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    is_night: bool,
) -> usize {
    let wgh_public_nodes: Vec<String> = doc
        .nodes
        .iter()
        .filter(|(_, nd)| nd.cell_id == 4616 && !nd.indoor && !nd.dungeon)
        .map(|(nid, _)| nid.clone())
        .collect();

    let mut head_by_hh: BTreeMap<String, String> = BTreeMap::new();
    for a in delta.actors.values() {
        if a.controller_id.is_some() || a.actor_id.starts_with("pl:") || !a.alive {
            continue;
        }
        if a.household_bond == "當家屋主" || a.household_bond == "一家之主" {
            head_by_hh.insert(a.household_id.clone(), a.display_name.clone());
        } else {
            head_by_hh
                .entry(a.household_id.clone())
                .or_insert_with(|| a.display_name.clone());
        }
    }

    let moved_ids: Vec<(String, &'static str, &'static str)> = delta
        .actors
        .iter()
        .filter_map(|(aid, a)| {
            if a.controller_id.is_some() || aid.starts_with("pl:") || !a.alive {
                return None;
            }
            let (inner_st, inner_alley_zh, _) = wgh_relocated_inner_alley_for_house(&a.home_node)?;
            Some((aid.clone(), inner_st, inner_alley_zh))
        })
        .collect();

    if moved_ids.is_empty() {
        return 0;
    }

    for (aid, inner_st, inner_alley_zh) in &moved_ids {
        let Some(act) = delta.actors.get_mut(aid) else {
            continue;
        };
        if is_wgh_outer_suburb_street(&act.work_node) {
            act.work_node = work_node_for_new_actor(doc, "white_gull_harbor", inner_st, &act.role);
        }
        if is_wgh_outer_suburb_street(&act.node_id) {
            act.node_id = if is_night {
                act.home_node.clone()
            } else {
                (*inner_st).to_string()
            };
        }
        let head_name = head_by_hh
            .get(&act.household_id)
            .cloned()
            .unwrap_or_else(|| act.display_name.clone());
        act.ancestor_note_zh = format!(
            "{head_name}一門原居白鷗港南門外坊，後隨港城增密遷入石牆內{inner_alley_zh}連排石木宅院安身立業"
        );
        let home_clone = act.home_node.clone();
        let work_clone = act.work_node.clone();
        let cur_clone = act.node_id.clone();
        act.mind.seed_local_map_knowledge(
            &home_clone,
            &work_clone,
            4616,
            wgh_public_nodes.iter().map(String::as_str),
        );
        act.mind.record_footstep(&cur_clone, 4616);
        let next_ltm_rev = act.mind.ltm.rev().saturating_add(1);
        act.mind.ltm.set_rev(next_ltm_rev);
        act.mark_mutated();
    }

    // 重鑄這 264 名遷入戶之人物列傳，使宅院門牌與城內老巷完全對齊並通過文學守門員
    let (_all_arcs, arcs_by_actor) = super::causal_arcs::generate_island_canonical_arcs(doc, delta);
    for (aid, _, _) in &moved_ids {
        let upgraded_bio = {
            let Some(ro) = delta.actors.get(aid) else {
                continue;
            };
            let my_arcs = arcs_by_actor.get(aid).map_or(&[][..], Vec::as_slice);
            super::population_v6_history::build_enriched_fallback_bio(doc, ro, my_arcs)
        };
        if let Some(act) = delta.actors.get_mut(aid) {
            act.bio_core_zh = upgraded_bio.clone();
            act.personal_bio_zh = upgraded_bio;
            act.mark_mutated();
        }
    }

    delta.rebuild_indexes();
    delta.extras_dirty = true;
    moved_ids.len()
}

fn is_coastal_town_outer_suburb_street(nid: &str) -> bool {
    matches!(
        nid,
        "oi:gull_tail_port:south_cape_fishery_ln"
            | "oi:gull_tail_port:salt_pan_ln"
            | "oi:gull_tail_port:hull_repair_ln"
            | "oi:gull_tail_port:outer_fishmarket_ln"
            | "oi:west_strait_ferry:shallow_ferry_ln"
            | "oi:west_strait_ferry:north_barge_ln"
            | "oi:west_strait_ferry:strait_warehouse_ln"
            | "oi:north_cape_beacon:leeward_cliff_ln"
            | "oi:north_cape_beacon:whale_oil_store_ln"
    )
}

/// 冪等線上熱遷移（`coastal_infill_v1`）：比照白鷗港邏輯，將鷗尾漁港（36 戶／216 人）、
/// 西峽渡口（30 戶／180 人）、北岬燈塔（16 戶／96 人）合計 82 戶（492 人）遷入各鎮城內／核心老巷，
/// 同步更新其工作節點、城內路徑記憶、家世註記與人物列傳，零銅幣漂移且完整保留既有物件與人際關係。
pub fn apply_coastal_towns_infill_v1_upgrade(
    doc: &WorldStaticDoc,
    delta: &mut IslandWorldDelta,
    is_night: bool,
) -> usize {
    let mut public_nodes_by_cell: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for (nid, nd) in &doc.nodes {
        if matches!(nd.cell_id, 4613 | 4321 | 4073) && !nd.indoor && !nd.dungeon {
            public_nodes_by_cell
                .entry(nd.cell_id)
                .or_default()
                .push(nid.clone());
        }
    }

    let mut head_by_hh: BTreeMap<String, String> = BTreeMap::new();
    for a in delta.actors.values() {
        if a.controller_id.is_some() || a.actor_id.starts_with("pl:") || !a.alive {
            continue;
        }
        if a.household_bond == "當家屋主" || a.household_bond == "一家之主" {
            head_by_hh.insert(a.household_id.clone(), a.display_name.clone());
        } else {
            head_by_hh
                .entry(a.household_id.clone())
                .or_insert_with(|| a.display_name.clone());
        }
    }

    let moved_ids: Vec<(String, &'static str, u32, &'static str, &'static str)> = delta
        .actors
        .iter()
        .filter_map(|(aid, a)| {
            if a.controller_id.is_some() || aid.starts_with("pl:") || !a.alive {
                return None;
            }
            let (town_slug, cell_id, inner_st, inner_alley_zh, _) =
                coastal_town_relocated_inner_alley_for_house(&a.home_node)?;
            Some((aid.clone(), town_slug, cell_id, inner_st, inner_alley_zh))
        })
        .collect();

    if moved_ids.is_empty() {
        return 0;
    }

    for (aid, town_slug, cell_id, inner_st, inner_alley_zh) in &moved_ids {
        let Some(act) = delta.actors.get_mut(aid) else {
            continue;
        };
        if is_coastal_town_outer_suburb_street(&act.work_node) {
            act.work_node = work_node_for_new_actor(doc, town_slug, inner_st, &act.role);
        }
        if is_coastal_town_outer_suburb_street(&act.node_id) {
            act.node_id = if is_night {
                act.home_node.clone()
            } else {
                (*inner_st).to_string()
            };
        }
        let head_name = head_by_hh
            .get(&act.household_id)
            .cloned()
            .unwrap_or_else(|| act.display_name.clone());
        act.ancestor_note_zh = match *town_slug {
            "gull_tail_port" => format!(
                "{head_name}一門原居鷗尾漁港北門外坊，後隨漁港增密遷入石牆內{inner_alley_zh}連排厚石漁宅安身立業"
            ),
            "west_strait_ferry" => format!(
                "{head_name}一門原居西峽渡口外圍坊巷，後隨渡口老街增密遷入核心{inner_alley_zh}連排商宅安身立業"
            ),
            "north_cape_beacon" => format!(
                "{head_name}一門原居北岬燈塔南門外塢，後隨石堡增密遷入玄武岩城牆內{inner_alley_zh}避風石屋安身立業"
            ),
            _ => format!("{head_name}一門後遷入核心老巷{inner_alley_zh}連排民宅安身立業"),
        };
        let home_clone = act.home_node.clone();
        let work_clone = act.work_node.clone();
        let cur_clone = act.node_id.clone();
        let locals = public_nodes_by_cell
            .get(cell_id)
            .map_or(&[][..], Vec::as_slice);
        act.mind.seed_local_map_knowledge(
            &home_clone,
            &work_clone,
            *cell_id,
            locals.iter().map(String::as_str),
        );
        act.mind.record_footstep(&cur_clone, *cell_id);
        let next_ltm_rev = act.mind.ltm.rev().saturating_add(1);
        act.mind.ltm.set_rev(next_ltm_rev);
        act.mark_mutated();
    }

    let (_all_arcs, arcs_by_actor) = super::causal_arcs::generate_island_canonical_arcs(doc, delta);
    for (aid, _, _, _, _) in &moved_ids {
        let upgraded_bio = {
            let Some(ro) = delta.actors.get(aid) else {
                continue;
            };
            let my_arcs = arcs_by_actor.get(aid).map_or(&[][..], Vec::as_slice);
            super::population_v6_history::build_enriched_fallback_bio(doc, ro, my_arcs)
        };
        if let Some(act) = delta.actors.get_mut(aid) {
            act.bio_core_zh = upgraded_bio.clone();
            act.personal_bio_zh = upgraded_bio;
            act.mark_mutated();
        }
    }

    delta.rebuild_indexes();
    delta.extras_dirty = true;
    moved_ids.len()
}
