//! WebSocket 可見人物增量差分器（`spawn / move / despawn`）與單元測試。

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::grid::outer_island::town_5m_visibility::VisibleActor5mPayload;

#[derive(Debug, Clone)]
struct TrackedActor5m {
    x: f32,
    y: f32,
    angle: f32,
    moving: bool,
    sight_alpha: f32,
    name: String,
    color: String,
    node_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MovedActor5mDelta {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub moving: bool,
    pub sight_alpha: f32,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct VisibilityActorsDelta {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spawn: Vec<VisibleActor5mPayload>,
    #[serde(rename = "move", skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<MovedActor5mDelta>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub despawn: Vec<String>,
}

impl VisibilityActorsDelta {
    pub fn is_empty(&self) -> bool {
        self.spawn.is_empty() && self.moved.is_empty() && self.despawn.is_empty()
    }
}

/// 追蹤單一連線「上次已下發給前端的可見人物集合」，計算精準 `spawn / move / despawn` 差分。
#[derive(Debug, Default)]
pub struct VisibilityDeltaTracker {
    tracked: HashMap<String, TrackedActor5m>,
}

impl VisibilityDeltaTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset_from(&mut self, visible: &[VisibleActor5mPayload]) {
        self.tracked.clear();
        for a in visible {
            self.tracked.insert(a.id.clone(), TrackedActor5m::from_payload(a));
        }
    }

    pub fn diff(&mut self, visible: &[VisibleActor5mPayload]) -> VisibilityActorsDelta {
        let mut out = VisibilityActorsDelta::default();
        let mut seen: HashSet<&str> = HashSet::with_capacity(visible.len());

        for a in visible {
            seen.insert(a.id.as_str());
            match self.tracked.get(&a.id) {
                None => {
                    out.spawn.push(a.clone());
                    self.tracked
                        .insert(a.id.clone(), TrackedActor5m::from_payload(a));
                }
                Some(prev) => {
                    if prev.name != a.name || prev.color != a.color || prev.node_id != a.node_id {
                        out.spawn.push(a.clone());
                        self.tracked
                            .insert(a.id.clone(), TrackedActor5m::from_payload(a));
                    } else if (prev.x - a.x).abs() > 0.008
                        || (prev.y - a.y).abs() > 0.008
                        || (prev.angle - a.angle).abs() > 0.03
                        || prev.moving != a.moving
                        || (prev.sight_alpha - a.sight_alpha).abs() > 0.02
                    {
                        out.moved.push(MovedActor5mDelta {
                            id: a.id.clone(),
                            x: a.x,
                            y: a.y,
                            angle: a.angle,
                            moving: a.moving,
                            sight_alpha: a.sight_alpha,
                        });
                        self.tracked
                            .insert(a.id.clone(), TrackedActor5m::from_payload(a));
                    }
                }
            }
        }

        let gone: Vec<String> = self
            .tracked
            .keys()
            .filter(|id| !seen.contains(id.as_str()))
            .cloned()
            .collect();
        for id in gone {
            self.tracked.remove(&id);
            out.despawn.push(id);
        }
        out.despawn.sort();
        out
    }
}

impl TrackedActor5m {
    fn from_payload(a: &VisibleActor5mPayload) -> Self {
        Self {
            x: a.x,
            y: a.y,
            angle: a.angle,
            moving: a.moving,
            sight_alpha: a.sight_alpha,
            name: a.name.clone(),
            color: a.color.clone(),
            node_id: a.node_id.clone(),
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::outer_island::town_5m_world::compiled_town_5m_world;
    use crate::grid::outer_island::clock_and_lang::current_solar_clock;
    use crate::grid::outer_island::engine::load_static_world_doc;
    use crate::grid::outer_island::town_5m_visibility::build_visible_5m_actors;
    use crate::grid::outer_island::town_5m_world::BLD_NONE;
    use crate::grid::outer_island::types::{IslandWorldDelta, UnifiedMindBody};

    fn mk_actor(id: &str, x: f32, y: f32, alpha: f32, moving: bool) -> VisibleActor5mPayload {
        VisibleActor5mPayload {
            id: id.to_string(),
            actor_id: id.to_string(),
            name: format!("居民_{id}"),
            glyph: "居".to_string(),
            role: "船夫".to_string(),
            race: "人類".to_string(),
            color: "#2c5b82".to_string(),
            node_id: "oi:white_gull_harbor:plaza".to_string(),
            x,
            y,
            angle: 0.0,
            moving,
            is_player: false,
            dist_m: 10.0,
            sight_alpha: alpha,
        }
    }

    #[test]
    fn visibility_delta_tracker_emits_exact_spawn_move_despawn() {
        let mut tracker = VisibilityDeltaTracker::new();

        // 1. 首次出現兩位 NPC -> 全部進入 spawn
        let frame1 = vec![
            mk_actor("npc:a", 100.0, 200.0, 1.0, false),
            mk_actor("npc:b", 102.0, 200.0, 0.8, true),
        ];
        let d1 = tracker.diff(&frame1);
        assert_eq!(d1.spawn.len(), 2);
        assert!(d1.moved.is_empty());
        assert!(d1.despawn.is_empty());

        // 2. 無變動 -> 空差分（零封包浪費）
        let d2 = tracker.diff(&frame1);
        assert!(d2.is_empty());

        // 3. npc:a 移動、npc:b 走進牆後被伺服器剔除、npc:c 新踏入 56m 視線
        let frame3 = vec![
            mk_actor("npc:a", 100.5, 200.0, 1.0, true),
            mk_actor("npc:c", 104.0, 200.0, 0.6, false),
        ];
        let d3 = tracker.diff(&frame3);
        assert_eq!(d3.spawn.len(), 1);
        assert_eq!(d3.spawn[0].id, "npc:c");
        assert_eq!(d3.moved.len(), 1);
        assert_eq!(d3.moved[0].id, "npc:a");
        assert_eq!(d3.despawn, vec!["npc:b".to_string()]);
    }

    #[test]
    fn visibility_delta_despawns_npc_when_stepping_behind_building_or_entering_door() {
        let world = compiled_town_5m_world();
        let doc = load_static_world_doc();
        let clk = current_solar_clock();
        let wgh = world
            .blueprints
            .iter()
            .find(|b| b.slug == "white_gull_harbor")
            .expect("wgh blueprint");
        let cx = wgh.cx as f32 + 0.5;
        let cy = wgh.cy as f32 + 0.5;

        // 找一格真實建築背後的位置（透過標準 sample_5m_tile 查詢，不直觸內部欄位）
        let mut behind_xy = None;
        'outer: for dy in 1..10_i32 {
            for dx in -6..=6_i32 {
                let tx = wgh.cx + dx;
                let ty = wgh.cy + dy;
                if crate::grid::outer_island::town_5m_collision::sample_5m_tile(world, tx, ty).bld
                    != BLD_NONE
                {
                    let bx = wgh.cx + dx * 2;
                    let by = wgh.cy + dy * 2;
                    let btile =
                        crate::grid::outer_island::town_5m_collision::sample_5m_tile(world, bx, by);
                    if btile.bld == BLD_NONE {
                        behind_xy = Some([bx as f32 + 0.5, by as f32 + 0.5]);
                        break 'outer;
                    }
                }
            }
        }
        let behind_xy = behind_xy.expect("must find position behind a building");

        let mut delta = IslandWorldDelta::default();
        let mut player = UnifiedMindBody {
            actor_id: "pl:ws_test".to_string(),
            controller_id: Some("ws_test".to_string()),
            display_name: "連線旅人".to_string(),
            alive: true,
            setup_done: true,
            node_id: "oi:white_gull_harbor:plaza".to_string(),
            world_5m_xy: Some([cx, cy]),
            last_active_unix: clk.real_unix,
            ..Default::default()
        };
        player.mark_mutated();
        delta.actors.insert(player.actor_id.clone(), player);

        let mut npc = UnifiedMindBody {
            actor_id: "npc:ws_walker".to_string(),
            display_name: "廣場水手".to_string(),
            alive: true,
            setup_done: true,
            node_id: "oi:white_gull_harbor:plaza".to_string(),
            world_5m_xy: Some([cx + 1.0, cy]),
            ..Default::default()
        };
        npc.mark_mutated();
        delta.actors.insert(npc.actor_id.clone(), npc);

        let mut tracker = VisibilityDeltaTracker::new();
        let vis1 = build_visible_5m_actors(
            world,
            &doc,
            &delta,
            delta.actors.get("pl:ws_test").unwrap(),
        );
        tracker.reset_from(&vis1);
        assert!(vis1.iter().any(|a| a.id == "npc:ws_walker"));

        // 1. NPC 走到建築物背後 -> 伺服器立刻產生 despawn，封包中絕不殘留
        delta.actors.get_mut("npc:ws_walker").unwrap().world_5m_xy = Some(behind_xy);
        let vis2 = build_visible_5m_actors(
            world,
            &doc,
            &delta,
            delta.actors.get("pl:ws_test").unwrap(),
        );
        let d2 = tracker.diff(&vis2);
        assert_eq!(d2.despawn, vec!["npc:ws_walker".to_string()]);
        assert!(d2.spawn.is_empty());

        // 2. NPC 重新走回空地 -> spawn；接著推門走入室內酒館 -> 立即 despawn
        delta.actors.get_mut("npc:ws_walker").unwrap().world_5m_xy = Some([cx + 1.0, cy]);
        let vis3 = build_visible_5m_actors(
            world,
            &doc,
            &delta,
            delta.actors.get("pl:ws_test").unwrap(),
        );
        let d3 = tracker.diff(&vis3);
        assert_eq!(d3.spawn.len(), 1);
        assert_eq!(d3.spawn[0].id, "npc:ws_walker");

        delta.actors.get_mut("npc:ws_walker").unwrap().node_id =
            "oi:white_gull_harbor:rusty_anchor_tavern".to_string();
        let vis4 = build_visible_5m_actors(
            world,
            &doc,
            &delta,
            delta.actors.get("pl:ws_test").unwrap(),
        );
        let d4 = tracker.diff(&vis4);
        assert_eq!(d4.despawn, vec!["npc:ws_walker".to_string()]);
    }
}
