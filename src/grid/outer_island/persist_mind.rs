//! 萬人級 `oi_actors` 熱狀態與 `oi_actor_minds` 長期記憶拆表增量落盤，以及只增不移之 `oi_node_intern` 節點整數字典。
//!
//! 設計不變量：
//! 1. `oi_actors.state_json` 不再重複攜帶 ~68 KB 的 `mind.ltm`，僅寫入 ~4.5 KB 熱身狀態與 `stm`；
//! 2. `oi_actor_minds.ltm_json` 僅於 `ltm_rev > flushed_ltm_rev`（或首次拆表遷移）時增量 upsert，且 `known_nodes` 透過 `oi_node_intern` 壓成緊湊 `u32` ID 陣列；
//! 3. `oi_node_intern` 嚴格只增不改、永不位移，未來銀鷗島擴編或啟動蒼淵主陸皆 100% 向下相容；
//! 4. 舊版存檔若 `oi_actor_minds` 尚無記錄，啟動時自動保留原 `oi_actors.state_json` 內之 `ltm` 並於同批平滑遷入 `oi_actor_minds`，零停機、零資料遺失。

use std::collections::{BTreeMap, BTreeSet};

use r2d2_postgres::postgres::types::ToSql;
use r2d2_postgres::postgres::{Client, Transaction};
use serde::{Deserialize, Serialize};

use super::mind::{
    HotSerializeGuard, LifeTurningPoint, LongTermMemory, SocialEvidenceSummary, SubjectiveEpisodeLtm,
};
use super::persist_schema::ActorMindCommitRow;
use super::types::{UnifiedMindBody, WorldStaticDoc};

const UNNEST_MIND_CHUNK: usize = 2_048;

/// 永久穩定的「節點字串 ↔ 正整數 ID (`1..`)」雙向字典（嚴格只增不改，跨版本永不位移）
#[derive(Debug, Clone, Default)]
pub struct NodeInternTable {
    node_to_id: BTreeMap<String, u32>,
    id_to_node: BTreeMap<u32, String>,
    next_id: u32,
    pending_new: Vec<(u32, String)>,
}

impl NodeInternTable {
    pub fn from_existing(pairs: Vec<(u32, String)>) -> Self {
        let mut tbl = Self::default();
        let mut max_id = 0u32;
        for (id, nid) in pairs {
            if id == 0 || nid.is_empty() {
                continue;
            }
            max_id = max_id.max(id);
            tbl.node_to_id.insert(nid.clone(), id);
            tbl.id_to_node.insert(id, nid);
        }
        tbl.next_id = max_id.saturating_add(1).max(1);
        tbl
    }

    pub fn ensure_static_doc_nodes(&mut self, doc: &WorldStaticDoc) {
        if self.next_id == 0 {
            self.next_id = 1;
        }
        for nid in doc.nodes.keys() {
            self.intern(nid);
        }
    }

    pub fn intern(&mut self, node_id: &str) -> u32 {
        if let Some(&existing) = self.node_to_id.get(node_id) {
            return existing;
        }
        if self.next_id == 0 {
            self.next_id = 1;
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let owned = node_id.to_string();
        self.node_to_id.insert(owned.clone(), id);
        self.id_to_node.insert(id, owned.clone());
        self.pending_new.push((id, owned));
        id
    }

    pub fn lookup_id(&self, node_id: &str) -> Option<u32> {
        self.node_to_id.get(node_id).copied()
    }

    pub fn resolve_node(&self, id: u32) -> Option<&str> {
        self.id_to_node.get(&id).map(String::as_str)
    }

    pub fn snapshot_pending_new(&self) -> Vec<(i32, String)> {
        self.pending_new
            .iter()
            .filter_map(|(id, nid)| i32::try_from(*id).ok().map(|v| (v, nid.clone())))
            .collect()
    }

    pub fn ack_committed_nodes(&mut self, committed: &[(i32, String)]) {
        if committed.is_empty() {
            return;
        }
        let mut committed_ids = BTreeSet::new();
        for (id_i32, nid) in committed {
            if let Ok(id_u32) = u32::try_from(*id_i32)
                && id_u32 > 0
            {
                committed_ids.insert(id_u32);
                self.node_to_id.entry(nid.clone()).or_insert(id_u32);
                self.id_to_node.entry(id_u32).or_insert_with(|| nid.clone());
                if id_u32 >= self.next_id {
                    self.next_id = id_u32.saturating_add(1);
                }
            }
        }
        self.pending_new
            .retain(|(id, _)| !committed_ids.contains(id));
    }

    pub fn len(&self) -> usize {
        self.id_to_node.len()
    }

    pub fn is_empty(&self) -> bool {
        self.id_to_node.is_empty()
    }
}

/// 緊湊落盤用 `LongTermMemory` 外殼：`known_nodes` 轉為 `u32` 整數陣列（單人省 ~11 KB），其餘欄位 100% 無損保留。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct CompactLtmWire {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    episodic: Vec<SubjectiveEpisodeLtm>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    turning_points: Vec<LifeTurningPoint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    known_node_ids: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    known_dynamic_nodes: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    known_cells: BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    price_impressions: BTreeMap<String, (i64, i64)>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    social: BTreeMap<String, SocialEvidenceSummary>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    recognized_faces: BTreeMap<String, i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    emergent_phase_name: Option<String>,
    #[serde(default)]
    mastery: super::phase_and_vessels::ProceduralMastery,
    #[serde(default)]
    map_memory: super::map_memory::ActorMapMemory,
}

/// 僅序列化 `oi_actors` 熱狀態 JSON（略去 `mind.ltm`，單人由 ~86.5 KB 降至 ~4.5 KB）。
pub fn serialize_hot_actor_json(actor: &UnifiedMindBody) -> Result<String, String> {
    let _guard = HotSerializeGuard::enter();
    serde_json::to_string(actor).map_err(|e| e.to_string())
}

/// 將 `LongTermMemory` 序列化為緊湊 `oi_actor_minds.ltm_json`（以 `NodeInternTable` 整數化 `known_nodes`）。
pub fn serialize_compact_ltm_json(
    ltm: &LongTermMemory,
    intern: &NodeInternTable,
    extra_intern: &mut BTreeMap<String, u32>,
    next_intern_id: &mut u32,
) -> Result<String, String> {
    let mut known_node_ids = Vec::with_capacity(ltm.known_nodes.len());
    let mut known_dynamic_nodes = Vec::new();
    for nid in &ltm.known_nodes {
        if let Some(id) = intern.lookup_id(nid) {
            known_node_ids.push(id);
        } else if let Some(&id) = extra_intern.get(nid) {
            known_node_ids.push(id);
        } else if *next_intern_id > 0 && *next_intern_id < (i32::MAX as u32) {
            let id = *next_intern_id;
            *next_intern_id = next_intern_id.saturating_add(1);
            extra_intern.insert(nid.clone(), id);
            known_node_ids.push(id);
        } else {
            known_dynamic_nodes.push(nid.clone());
        }
    }
    let wire = CompactLtmWire {
        episodic: ltm.episodic.clone(),
        turning_points: ltm.turning_points.clone(),
        known_node_ids,
        known_dynamic_nodes,
        known_cells: ltm.known_cells.clone(),
        price_impressions: ltm.price_impressions.clone(),
        social: ltm.social.clone(),
        recognized_faces: ltm.recognized_faces.clone(),
        emergent_phase_name: ltm.emergent_phase_name.clone(),
        mastery: ltm.mastery.clone(),
        map_memory: ltm.map_memory.clone(),
    };
    serde_json::to_string(&wire).map_err(|e| e.to_string())
}

/// 自 `oi_actor_minds.ltm_json` 100% 無損還原 `LongTermMemory`。
pub fn deserialize_compact_ltm_json(
    raw: &str,
    intern: &NodeInternTable,
) -> Result<LongTermMemory, String> {
    let wire: CompactLtmWire = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let mut known_nodes = BTreeSet::new();
    for id in wire.known_node_ids {
        if let Some(nid) = intern.resolve_node(id) {
            known_nodes.insert(nid.to_string());
        } else {
            return Err(format!("unknown intern_id {id} in oi_actor_minds"));
        }
    }
    for dyn_nid in wire.known_dynamic_nodes {
        known_nodes.insert(dyn_nid);
    }
    Ok(LongTermMemory {
        episodic: wire.episodic,
        turning_points: wire.turning_points,
        cold_outbox: Vec::new(),
        known_nodes,
        known_cells: wire.known_cells,
        price_impressions: wire.price_impressions,
        social: wire.social,
        recognized_faces: wire.recognized_faces,
        emergent_phase_name: wire.emergent_phase_name,
        mastery: wire.mastery,
        map_memory: wire.map_memory,
    })
}

/// 啟動時自 PG 載入 `oi_node_intern` 與 `oi_actor_minds`。
pub fn load_node_intern_and_minds_pg(
    conn: &mut Client,
    doc: &WorldStaticDoc,
) -> Result<(NodeInternTable, BTreeMap<String, (u64, String)>), String> {
    let irows = conn
        .query("SELECT intern_id, node_id FROM oi_node_intern", &[])
        .map_err(|e| e.to_string())?;
    let mut pairs = Vec::with_capacity(irows.len());
    for r in irows {
        let id_i32: i32 = r.get(0);
        let nid: String = r.get(1);
        if let Ok(id_u32) = u32::try_from(id_i32) {
            pairs.push((id_u32, nid));
        }
    }
    let mut intern = NodeInternTable::from_existing(pairs);
    intern.ensure_static_doc_nodes(doc);

    let mrows = conn
        .query("SELECT actor_id, ltm_rev, ltm_json FROM oi_actor_minds", &[])
        .map_err(|e| e.to_string())?;
    let mut minds = BTreeMap::new();
    for r in mrows {
        let aid: String = r.get(0);
        let rev_i64: i64 = r.get(1);
        let ltm_json: String = r.get(2);
        let rev_u64 = u64::try_from(rev_i64.max(1)).unwrap_or(1);
        minds.insert(aid, (rev_u64, ltm_json));
    }
    Ok((intern, minds))
}

/// 同一 PG 原子交易內寫入新增之 `oi_node_intern`、同步刪除 `obsolete_actor_ids` 並批量 upsert `oi_actor_minds`。
pub fn flush_node_intern_and_minds_tx(
    tx: &mut Transaction<'_>,
    new_intern_nodes: &[(i32, String)],
    obsolete_actor_ids: &[String],
    mind_rows: &[ActorMindCommitRow],
) -> Result<(), String> {
    if !new_intern_nodes.is_empty() {
        for chunk in new_intern_nodes.chunks(UNNEST_MIND_CHUNK) {
            let mut ids = Vec::with_capacity(chunk.len());
            let mut nids = Vec::with_capacity(chunk.len());
            for (id, nid) in chunk {
                ids.push(*id);
                nids.push(nid.clone());
            }
            tx.execute(
                "INSERT INTO oi_node_intern (intern_id, node_id)
                 SELECT u.id, u.nid
                 FROM UNNEST($1::int4[], $2::text[]) AS u(id, nid)
                 ON CONFLICT (node_id) DO NOTHING",
                &[&ids as &(dyn ToSql + Sync), &nids],
            )
            .map_err(|e| e.to_string())?;
        }
    }

    if !obsolete_actor_ids.is_empty() {
        tx.execute(
            "DELETE FROM oi_actor_minds WHERE actor_id = ANY($1::text[])",
            &[&obsolete_actor_ids],
        )
        .map_err(|e| e.to_string())?;
    }

    for chunk in mind_rows.chunks(UNNEST_MIND_CHUNK) {
        let mut aids = Vec::with_capacity(chunk.len());
        let mut revs = Vec::with_capacity(chunk.len());
        let mut jsons = Vec::with_capacity(chunk.len());
        for r in chunk {
            aids.push(r.actor_id.clone());
            revs.push(r.ltm_rev_i64);
            jsons.push(r.ltm_json.clone());
        }
        let affected = tx
            .execute(
                "INSERT INTO oi_actor_minds (actor_id, ltm_rev, ltm_json, updated_at)
                 SELECT u.aid, u.rv, u.lj, now()
                 FROM UNNEST($1::text[], $2::bigint[], $3::text[]) AS u(aid, rv, lj)
                 ON CONFLICT (actor_id) DO UPDATE SET
                    ltm_rev = EXCLUDED.ltm_rev,
                    ltm_json = EXCLUDED.ltm_json,
                    updated_at = now()
                 WHERE oi_actor_minds.ltm_rev <= EXCLUDED.ltm_rev",
                &[&aids as &(dyn ToSql + Sync), &revs, &jsons],
            )
            .map_err(|e| e.to_string())?;
        if affected != chunk.len() as u64 {
            return Err(format!(
                "oi_actor_minds ltm_rev guard rejected {} of {} rows (atomic rollback)",
                chunk.len() as u64 - affected,
                chunk.len()
            ));
        }
    }
    Ok(())
}

/// 供 `prepare_commit_batch`（唯讀借用 `&IslandWorldDelta`）安全產生待新增的 `oi_node_intern` 項目。
pub fn next_intern_id_hint(intern: &NodeInternTable) -> u32 {
    intern.next_id.max(1)
}
