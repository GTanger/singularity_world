//! 全島角色統一大腦輔助（`玩家 ≡ NPC` 單一真相：聚落定位、就近安歇點、真實買家媒合、離線方針偏好權重與經歷日誌）。

use super::clock_and_lang::SolarClockSnapshot;
use super::commercial_venues::is_grain_restock_venue;
use super::offline_autonomy::{normalize_offline_policy, push_offline_diary};
use super::types::{IslandWorldDelta, UnifiedMindBody, WorldStaticDoc};

pub(super) const OFFLINE_PLAYER_COPPER_RESERVE: i64 = 10;

pub(super) const FORAGED_SELLABLE_SLUGS: &[(&str, i64)] = &[
    ("fresh_fish_basket", 5),
    ("shellfish_meat", 4),
    ("salt_fish_barrel", 6),
    ("wheat_grain", 4),
    ("wild_berries", 3),
    ("iron_ore", 5),
    ("black_coal", 4),
    ("charcoal_sack", 4),
    ("timber_log", 4),
    ("driftwood", 4),
    ("herb_bundle", 4),
    ("quarantine_wormwood", 4),
];

pub(super) fn is_raw_food_market_slug(slug: &str) -> bool {
    matches!(
        slug,
        "fresh_fish_basket"
            | "shellfish_meat"
            | "salt_fish_barrel"
            | "wheat_grain"
            | "wild_berries"
    )
}

/// 解析節點代碼所屬之聚落前綴（如 `oi:west_strait_ferry:dock` -> `Some("west_strait_ferry")`；非聚落荒野回傳 `None`）。
pub(super) fn node_settlement_slug(node_id: &str) -> Option<&str> {
    let mut parts = node_id.split(':');
    let prefix = parts.next()?;
    if prefix != "oi" {
        return None;
    }
    let slug = parts.next()?;
    if slug.is_empty() || slug.starts_with("dng_") || slug.starts_with("wild") || slug.starts_with("road") {
        return None;
    }
    Some(slug)
}

/// 統一判斷角色當前所處之有效聚落（先看當下所在節點，若在荒野再退回房產／家戶／原籍，確保玩家與外地旅人皆就地覓食安歇）。
pub(super) fn resolve_local_town_slug<'a>(doc: &'a WorldStaticDoc, a: &'a UnifiedMindBody) -> &'a str {
    if let Some(slug) = node_settlement_slug(&a.node_id) {
        return slug;
    }
    if let Some(ref oh) = a.owned_house_node
        && let Some(slug) = node_settlement_slug(oh)
    {
        return slug;
    }
    if !a.household_id.is_empty() {
        return super::world_weave_bio::settlement_slug_of(&a.household_id);
    }
    if let Some(slug) = node_settlement_slug(&a.home_node) {
        return slug;
    }
    let _ = doc;
    "white_gull_harbor"
}

/// 全島共用之「合理安歇／就寢節點」解析（玩家與 NPC 完全同一條規則）：
/// 1. 在當前同聚落擁有自置房產 -> 回自家房產；
/// 2. 在當前同聚落持有有效客房（`inn_nights_left > 0`）-> 回客房；
/// 3. `home_node` 在當前同聚落且為室內居所 -> 回 `home_node`；
/// 4. 異地旅人／無房產者 -> 就近前往當前所在聚落酒館或旅社大廳避寒（絕不半夜跨荒野回原籍）。
pub(super) fn resolve_local_rest_node(
    doc: &WorldStaticDoc,
    a: &UnifiedMindBody,
    local_tav_opt: Option<&str>,
) -> String {
    let cur_slug = node_settlement_slug(&a.node_id);
    let same_town = |nid: &str| -> bool {
        match (cur_slug, node_settlement_slug(nid)) {
            (Some(c), Some(t)) => c == t,
            (None, _) => true,
            (Some(_), None) => false,
        }
    };

    if let Some(ref oh) = a.owned_house_node
        && doc.nodes.contains_key(oh)
        && same_town(oh)
    {
        return oh.clone();
    }
    if a.inn_nights_left > 0
        && let Some(ref rm) = a.assigned_inn_room
        && doc.nodes.contains_key(rm)
        && same_town(rm)
    {
        return rm.clone();
    }
    if doc.nodes.get(&a.home_node).is_some_and(|n| n.indoor) && same_town(&a.home_node) {
        return a.home_node.clone();
    }
    if let Some(tav) = local_tav_opt
        && doc.nodes.contains_key(tav)
        && same_town(tav)
    {
        return tav.to_string();
    }
    if let Some(slug) = cur_slug
        && let Some(tav) = super::real_livelihood::indexed_town_taverns(doc, slug).first()
    {
        return tav.clone();
    }
    a.owned_house_node
        .clone()
        .unwrap_or_else(|| a.home_node.clone())
}

/// 統一解析角色當下可上工之合理節點（在當地有本業工位則回本業；異地或無固定舖位者就近找同鎮開放碼頭或開爐鍛鐵鋪幫工）。
pub(super) fn resolve_local_work_node(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    a: &UnifiedMindBody,
    local_town_slug: &str,
) -> String {
    let prefix = format!("oi:{local_town_slug}:");
    let work_in_town = a.work_node.starts_with(&prefix) && doc.nodes.contains_key(&a.work_node);
    if work_in_town {
        let is_cold_smithy = doc.nodes.get(&a.work_node).is_some_and(|n| {
            n.kind == "shop"
                && (n.name.contains("鍛鐵") || n.name.contains("鐵匠"))
                && super::live_commodities::is_smithy_forge_cold(delta, &n.id)
        });
        if !is_cold_smithy || a.role.contains("鐵匠") || a.role.contains("學徒") {
            return a.work_node.clone();
        }
    }
    // 就近找同鎮已知之開放鍛鋪或碼頭幫工（$O(1)$ 查靜態索引，適用於跨鎮旅人與離線幫工之玩家）
    if let Some(alt) = super::real_livelihood::indexed_town_work_alts(doc, local_town_slug)
        .iter()
        .find(|nid| {
            a.mind.ltm.known_nodes.contains(*nid)
                && doc.nodes.get(*nid).is_some_and(|n| {
                    n.kind == "dock"
                        || !super::live_commodities::is_smithy_forge_cold(delta, &n.id)
                })
        })
    {
        return alt.clone();
    }
    a.work_node.clone()
}

/// 玩家離線前設定之自主行事方針偏好權重（僅作為統一大腦 `evaluate_personalized_desire` 的傾向加權，絕不覆寫真實生存需求與世界代價）。
pub(super) fn offline_policy_bias(a: &UnifiedMindBody, kind: &str) -> i32 {
    if a.controller_id.is_none() {
        return 0;
    }
    match (normalize_offline_policy(&a.offline_policy), kind) {
        ("rest_inn", "home_meal_rest") => 36,
        ("rest_inn", "go_home_sleep") => 30,
        ("rest_inn", "walk_work") => -28,
        ("rest_inn", "forage_wild") => -24,
        ("rest_inn", "fish_coast") => -24,
        ("rest_inn", "haul_dock_cargo") => -24,
        ("rest_inn", "restock_larder") => -32,
        ("work_livelihood", "walk_work") => 34,
        ("work_livelihood", "craft_hone") => 14,
        ("forage_patrol", "forage_wild") => 36,
        ("forage_patrol", "sell_foraged") => 26,
        ("social_tavern", "tavern_unwind") => 32,
        ("social_tavern", "visit_confidant") => 24,
        _ => 0,
    }
}

/// 單一真相買家媒合（$O(1)$ 查預建鋪主表）：供 `desire_sim`（出發決策）與 `desire_effects`（到店結算）共用。
/// - 食材類（鮮魚／海貝／鹹魚／麥穀／野果）：優先交給當地缺糧酒館或糧行轉煮出餐（看真實酒館口糧庫存上限，且當掌櫃暫時周轉緊時可由市政儲糧專款承接）；
/// - 工業原材類（礦／炭／木／藥草）：交由本鎮對應匠鋪／藥堂收購。
#[expect(
    clippy::too_many_arguments,
    reason = "single-truth market buyer matcher with optional pre-built O(1) index"
)]
pub(super) fn find_real_foraged_buyer<F>(
    doc: &WorldStaticDoc,
    delta: &IslandWorldDelta,
    idx_opt: Option<&super::commercial_venues::BellDecisionIndex>,
    seller_id: &str,
    seller_town_cell: u32,
    slug: &str,
    price: i64,
    tav_opt: Option<&str>,
    keeper_opt: Option<&str>,
    mut can_enter_node: F,
) -> Option<(String, String)>
where
    F: FnMut(&str) -> bool,
{
    let is_food = is_raw_food_market_slug(slug);
    let town_food_cap =
        super::economy_valves::town_tavern_larder_cap(doc, delta, seller_town_cell).max(240);
    let treasury_can_backstop = is_food && delta.municipal_treasury_copper > 4_000 + price;

    // 食材優先直供本鎮酒館／飯寮／糧行廚房：依賣家雜湊輪詢本鎮所有商業餐飲與糧行分流交貨，避免全員擠爆單一主酒館門口大街！
    if is_food
        && let Some(kid) = keeper_opt
        && kid != seller_id
        && let Some(ka) = delta.actors.get(kid)
        && ka.alive
        && (ka.copper >= price + 6 || treasury_can_backstop)
    {
        let main_wkey = tav_opt.unwrap_or(ka.work_node.as_str());
        let cur_rations = super::household_economy::count_box_home_rations_only(ka, main_wkey);
        if cur_rations < town_food_cap {
            if let Some(town_slug) = node_settlement_slug(main_wkey) {
                let venues: Vec<&str> = super::commercial_venues::ALL_COMMERCIAL_VENUES
                    .iter()
                    .filter(|v| v.town_slug == town_slug && doc.nodes.contains_key(v.node_id))
                    .map(|v| v.node_id)
                    .collect();
                if !venues.is_empty() {
                    let mut h: usize = 5381;
                    for b in seller_id.as_bytes() {
                        h = h.wrapping_mul(33).wrapping_add(usize::from(*b));
                    }
                    let start = h % venues.len();
                    let mut best: Option<(usize, &str)> = None;
                    for off in 0..venues.len() {
                        let vnid = venues[(start + off) % venues.len()];
                        if !can_enter_node(vnid) {
                            continue;
                        }
                        let load = idx_opt
                            .map(|idx| idx.venue_load_of(vnid))
                            .unwrap_or_else(|| {
                                delta.node_occupants.get(vnid).map_or(0, |s| s.len())
                            });
                        let cap = super::commercial_venues::venue_seat_capacity(vnid).unwrap_or(24);
                        if load < cap {
                            return Some((kid.to_string(), vnid.to_string()));
                        }
                        if best.is_none_or(|(bl, _)| load < bl) {
                            best = Some((load, vnid));
                        }
                    }
                    if let Some((_, least_nid)) = best {
                        return Some((kid.to_string(), least_nid.to_string()));
                    }
                }
            }
            if can_enter_node(main_wkey) {
                return Some((kid.to_string(), main_wkey.to_string()));
            }
        }
    }

    let check_shop = |bid: &str, wnode: &str, skind: &str| -> bool {
        if bid == seller_id {
            return false;
        }
        let Some(ba) = delta.actors.get(bid) else {
            return false;
        };
        if !ba.alive || (ba.copper < price + 12 && !treasury_can_backstop) {
            return false;
        }
        let role_match = match slug {
            "iron_ore" | "black_coal" | "charcoal_sack" => skind == "smithy",
            "driftwood" | "timber_log" => {
                skind == "carpentry"
                    || skind == "carriage"
                    || (skind == "smithy"
                        && super::live_commodities::count_smithy_fuel(delta, wnode) < 6)
            }
            "wheat_grain" | "fresh_fish_basket" | "shellfish_meat" | "salt_fish_barrel"
            | "wild_berries" => skind == "tavern" || is_grain_restock_venue(wnode),
            _ => skind == "apothecary" || skind == "tavern",
        };
        if !role_match {
            return false;
        }
        if is_food {
            super::household_economy::count_box_home_rations_only(ba, wnode) < town_food_cap
        } else {
            let cur_cnt: u32 = ba.inn_lockers.get(wnode).map_or(0, |v| {
                v.iter().filter(|i| i.slug == slug).map(|i| i.count).sum()
            });
            cur_cnt < 36
        }
    };

    if let Some(idx) = idx_opt {
        if let Some(list) = idx.shop_buyers_by_town.get(&seller_town_cell) {
            for (bid, wnode, skind) in list {
                if check_shop(bid, wnode, skind) && can_enter_node(wnode) {
                    return Some((bid.clone(), wnode.clone()));
                }
            }
        }
    } else {
        for (bid, ba) in &delta.actors {
            let Some(wnd) = doc.nodes.get(&ba.work_node) else {
                continue;
            };
            if wnd.kind != "shop"
                || !super::shop_leases::actor_operates_shop(delta, bid, &ba.work_node)
                || super::rural_migrate::nearest_core_town_cell_id(doc, wnd.cell_id)
                    != seller_town_cell
            {
                continue;
            }
            let skind = super::shop_leases::infer_shop_kind(wnd);
            if check_shop(bid, &ba.work_node, skind) && can_enter_node(&ba.work_node) {
                return Some((bid.clone(), ba.work_node.clone()));
            }
        }
    }

    let kid = keeper_opt?;
    let ka = delta.actors.get(kid)?;
    if kid == seller_id || !ka.alive || (ka.copper < price + 12 && !treasury_can_backstop) {
        return None;
    }
    let wkey = tav_opt.unwrap_or(ka.work_node.as_str()).to_string();
    if !can_enter_node(&wkey) {
        return None;
    }
    if is_food {
        let cur_rations = super::household_economy::count_box_home_rations_only(ka, &wkey);
        (cur_rations < town_food_cap).then(|| (kid.to_string(), wkey))
    } else {
        let cur_cnt: u32 = ka.inn_lockers.get(&wkey).map_or(0, |v| {
            v.iter().filter(|i| i.slug == slug).map(|i| i.count).sum()
        });
        (cur_cnt < 36).then(|| (kid.to_string(), wkey))
    }
}

/// 離線玩家透過統一大腦完成行動後，寫入去數值化經歷日誌供重返操作時回顧（`DESIGN_KEYWORDS.md` L175）。
pub(super) fn record_offline_diary_for_decision(
    doc: &WorldStaticDoc,
    a: &mut UnifiedMindBody,
    clock: &SolarClockSnapshot,
    kind: &str,
    node_id: &str,
) {
    if a.controller_id.is_none() {
        return;
    }
    let place = doc
        .nodes
        .get(node_id)
        .map_or("當地", |n| n.name.split('・').next_back().unwrap_or(&n.name));
    let entry = match kind {
        "walk_work" => format!("你在{place}搭手做了一陣活計，肩臂微痠卻也掙下些許營生。"),
        "go_home_sleep" => format!("夜深倦意襲來，你在{place}尋得安穩處歇下養神。"),
        "home_meal_rest" => format!("你在{place}緩了口氣，整頓行囊與腹中饑意。"),
        "buy_meal" => format!("腹中空乏，你進{place}叫了份熱食果腹暖身。"),
        "restock_larder" => format!("見存糧見底，你往{place}順手補了些乾糧備用。"),
        "forage_wild" => format!("你順路到{place}一帶仔細翻找，順手採拾了些可用物產。"),
        "fish_coast" => format!("你趁潮走到{place}下網拉魚採貝，提了滿手生鮮漁獲上岸。"),
        "salt_fish" => format!("你在{place}把剛上岸的鮮魚剖洗抹鹽，裝成耐放的鹹魚桶。"),
        "farm_work" => format!("你到{place}的田壟裡揮鋤照料麥苗、打理農活。"),
        "haul_dock_cargo" => format!("你在{place}核對竹籌扛起商船卸下的貨箱準備送往城內鋪子。"),
        "deliver_dock_cargo" => format!("你把肩頭沉甸甸的貨箱穩穩送到{place}卸下，領了份實在腳錢。"),
        "patrol_beat" => format!("你沿著{place}一帶實地巡防查哨，走完這段城坊路線。"),
        "sell_foraged" => format!("你把背囊裡採得的物料送到{place}脫手換成銀錢。"),
        "tavern_unwind" => format!("你在{place}坐了會兒聽聽街坊風聲，順帶舒展緊繃的心神。"),
        "visit_confidant" => format!("你趁空去{place}探望熟人敘了幾句家常。"),
        "craft_hone" => format!("你在{place}靜下心擦拭打磨隨身【{}】，手感愈發順手。", a.bound_weapon.name),
        "pay_debt" => format!("你赴{place}把先前欠下的帳目了清，心頭鬆快不少。"),
        _ => return,
    };
    push_offline_diary(a, clock, entry);
}
