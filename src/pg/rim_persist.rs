//! 輕量版 2D 開放世界 PostgreSQL 稀疏持久化模組（工作階段、`rim_actor_state`、`rim_micro_overlay`）。

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use crate::grid::substrate::rim_sim::{ActorFaction, RimActor};
use crate::grid::substrate::rim_world::{
    BlueprintJob, GroundStack, MicroCellOverlay, RimItemKind, StructureKind, micro_to_macro,
};
use crate::store::sql::DbPool;

const CREATE_TABLES: &str = "
CREATE TABLE IF NOT EXISTS rim_http_sessions (
    sid TEXT PRIMARY KEY,
    player_id TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS rim_actor_state (
    actor_key TEXT PRIMARY KEY,
    actor_id INTEGER NOT NULL DEFAULT 0,
    entity_id TEXT,
    glyph TEXT NOT NULL,
    name TEXT NOT NULL,
    gender TEXT NOT NULL DEFAULT 'M',
    soul_seed BIGINT NOT NULL DEFAULT 0,
    role_tag TEXT NOT NULL,
    faction TEXT NOT NULL,
    px REAL NOT NULL,
    py REAL NOT NULL,
    facing_rad REAL NOT NULL,
    hp INTEGER NOT NULL,
    max_hp INTEGER NOT NULL,
    equipped_tool TEXT,
    carrying_json TEXT,
    inventory_json TEXT NOT NULL DEFAULT '[]',
    autopilot BOOLEAN NOT NULL DEFAULT false,
    directive TEXT NOT NULL DEFAULT '',
    activity_tag TEXT NOT NULL DEFAULT '',
    last_active_unix BIGINT NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS rim_micro_overlay (
    mx INTEGER NOT NULL,
    my INTEGER NOT NULL,
    gx INTEGER NOT NULL,
    gy INTEGER NOT NULL,
    cleared_natural BOOLEAN NOT NULL DEFAULT false,
    structure TEXT,
    blueprint_json TEXT,
    ground_item_json TEXT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (mx, my)
);
CREATE INDEX IF NOT EXISTS idx_rim_micro_overlay_macro ON rim_micro_overlay (gx, gy);
ALTER TABLE rim_actor_state ADD COLUMN IF NOT EXISTS hunger SMALLINT NOT NULL DEFAULT 86;
ALTER TABLE rim_actor_state ADD COLUMN IF NOT EXISTS thirst SMALLINT NOT NULL DEFAULT 88;
ALTER TABLE rim_actor_state ADD COLUMN IF NOT EXISTS stamina SMALLINT NOT NULL DEFAULT 90;
ALTER TABLE rim_actor_state ADD COLUMN IF NOT EXISTS magnesium INTEGER NOT NULL DEFAULT 18;
ALTER TABLE rim_actor_state ADD COLUMN IF NOT EXISTS equipped_hat BOOLEAN NOT NULL DEFAULT true;
ALTER TABLE rim_actor_state ADD COLUMN IF NOT EXISTS equipped_pack BOOLEAN NOT NULL DEFAULT true;
ALTER TABLE rim_actor_state ADD COLUMN IF NOT EXISTS known_by_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE rim_actor_state ADD COLUMN IF NOT EXISTS phase_json TEXT NOT NULL DEFAULT '{}';
ALTER TABLE rim_micro_overlay ADD COLUMN IF NOT EXISTS eco_ticks SMALLINT NOT NULL DEFAULT 0;
CREATE TABLE IF NOT EXISTS rim_settlement_vault (
    vault_id SMALLINT PRIMARY KEY,
    vault_mg BIGINT NOT NULL DEFAULT 120,
    hunting_pressure INTEGER NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
";

/// 冪等建立 2D 世界工作階段、實體與微格覆寫資料表。
pub fn ensure_schema(pool: &DbPool) -> Result<(), String> {
    let mut conn = pool.get().map_err(|e| e.to_string())?;
    conn.batch_execute(CREATE_TABLES)
        .map_err(|e| e.to_string())?;
    conn.batch_execute(
        "ALTER TABLE rim_http_sessions ADD COLUMN IF NOT EXISTS created_at TIMESTAMPTZ NOT NULL DEFAULT now();",
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn save_session(
    pool: &DbPool,
    sid: &str,
    player_id: &str,
    idle_ttl_secs: i64,
    hard_ttl_secs: i64,
) -> Result<(), String> {
    let mut conn = pool.get().map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO rim_http_sessions (sid, player_id, created_at, updated_at)
         VALUES ($1, $2, now(), now())
         ON CONFLICT (sid) DO UPDATE SET player_id = EXCLUDED.player_id, created_at = now(), updated_at = now()",
        &[&sid, &player_id],
    )
    .map_err(|e| e.to_string())?;
    let idle_f = idle_ttl_secs.max(60) as f64;
    let hard_f = hard_ttl_secs.max(60) as f64;
    let _ = conn.execute(
        "DELETE FROM rim_http_sessions
         WHERE updated_at <= now() - ($1::double precision * interval '1 second')
            OR created_at <= now() - ($2::double precision * interval '1 second')",
        &[&idle_f, &hard_f],
    );
    Ok(())
}

pub fn resolve_session(
    pool: &DbPool,
    sid: &str,
    idle_ttl_secs: i64,
    hard_ttl_secs: i64,
) -> Option<(String, i64, i64)> {
    let mut conn = pool.get().ok()?;
    let idle_f = idle_ttl_secs.max(60) as f64;
    let hard_f = hard_ttl_secs.max(60) as f64;
    let row = conn
        .query_opt(
            "SELECT player_id,
                    EXTRACT(EPOCH FROM created_at)::bigint,
                    EXTRACT(EPOCH FROM updated_at)::bigint,
                    (updated_at + ($2::double precision * interval '1 second') > now()
                     AND created_at + ($3::double precision * interval '1 second') > now())
             FROM rim_http_sessions WHERE sid = $1",
            &[&sid, &idle_f, &hard_f],
        )
        .ok()??;
    let player_id: String = row.get(0);
    let created_unix: i64 = row.get(1);
    let updated_unix: i64 = row.get(2);
    let valid: bool = row.get(3);
    if !valid {
        let _ = conn.execute("DELETE FROM rim_http_sessions WHERE sid = $1", &[&sid]);
        return None;
    }
    Some((player_id, created_unix, updated_unix))
}

pub fn touch_session(pool: &DbPool, sid: &str) -> Result<(), String> {
    let mut conn = pool.get().map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE rim_http_sessions SET updated_at = now() WHERE sid = $1",
        &[&sid],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn delete_session(pool: &DbPool, sid: &str) -> Result<(), String> {
    let mut conn = pool.get().map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM rim_http_sessions WHERE sid = $1", &[&sid])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn load_all_overlays(pool: &DbPool) -> Result<HashMap<(i32, i32), MicroCellOverlay>, String> {
    let mut conn = pool.get().map_err(|e| e.to_string())?;
    let rows = conn
        .query(
            "SELECT mx, my, cleared_natural, structure, blueprint_json, ground_item_json, eco_ticks
             FROM rim_micro_overlay",
            &[],
        )
        .map_err(|e| e.to_string())?;
    let mut out = HashMap::with_capacity(rows.len());
    for row in rows {
        let mx: i32 = row.get(0);
        let my: i32 = row.get(1);
        let cleared_natural: bool = row.get(2);
        let structure: Option<String> = row.get(3);
        let blueprint_json: Option<String> = row.get(4);
        let ground_item_json: Option<String> = row.get(5);
        let eco_ticks: i16 = row.get(6);
        let ov = MicroCellOverlay {
            cleared_natural,
            structure: structure.and_then(|s| serde_json::from_str::<StructureKind>(&s).ok()),
            blueprint: blueprint_json.and_then(|s| serde_json::from_str::<BlueprintJob>(&s).ok()),
            ground_item: ground_item_json
                .and_then(|s| serde_json::from_str::<GroundStack>(&s).ok()),
            eco_ticks: eco_ticks.max(0) as u16,
        };
        if !ov.is_pristine() {
            out.insert((mx, my), ov);
        }
    }
    Ok(out)
}

pub fn load_all_actors(pool: &DbPool) -> Result<Vec<RimActor>, String> {
    let mut conn = pool.get().map_err(|e| e.to_string())?;
    let rows = conn
        .query(
            "SELECT actor_key, actor_id, entity_id, glyph, name, gender, soul_seed, role_tag,
                    faction, px, py, facing_rad, hp, max_hp, equipped_tool, carrying_json,
                    inventory_json, autopilot, directive, activity_tag, last_active_unix,
                    hunger, thirst, stamina, magnesium, equipped_hat, equipped_pack, known_by_json, phase_json
             FROM rim_actor_state
             ORDER BY actor_id ASC, actor_key ASC",
            &[],
        )
        .map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(rows.len());
    for (idx, row) in rows.into_iter().enumerate() {
        let actor_key: String = row.get(0);
        let raw_id: i32 = row.get(1);
        let entity_id: Option<String> = row.get(2);
        let faction_str: String = row.get(8);
        let faction =
            serde_json::from_str::<ActorFaction>(&faction_str).unwrap_or(ActorFaction::Settler);
        let equipped_tool = row
            .get::<_, Option<String>>(14)
            .and_then(|s| serde_json::from_str::<RimItemKind>(&s).ok());
        let carrying = row
            .get::<_, Option<String>>(15)
            .and_then(|s| serde_json::from_str::<GroundStack>(&s).ok());
        let inventory_raw: String = row.get(16);
        let inventory =
            serde_json::from_str::<Vec<GroundStack>>(&inventory_raw).unwrap_or_default();
        let actor_id = if raw_id > 0 { raw_id as usize } else { idx + 1 };
        let hunger = row.get::<_, i16>(21).clamp(0, 100) as u8;
        let thirst = row.get::<_, i16>(22).clamp(0, 100) as u8;
        let stamina = row.get::<_, i16>(23).clamp(0, 100) as u8;
        let magnesium = row.get::<_, i32>(24).max(0) as u32;
        let equipped_hat: bool = row.get(25);
        let equipped_pack: bool = row.get(26);
        let known_raw: String = row.get(27);
        let known_by = serde_json::from_str::<Vec<String>>(&known_raw).unwrap_or_default();
        let phase_raw: String = row.get(28);
        let mut actor = RimActor {
            id: actor_id,
            code: actor_key.clone(),
            actor_key,
            entity_id,
            glyph: row.get(3),
            name: row.get(4),
            gender: row.get(5),
            soul_seed: row.get(6),
            role_tag: row.get(7),
            faction,
            is_player: false,
            autopilot: row.get(17),
            running: false,
            px: row.get(9),
            py: row.get(10),
            facing_rad: row.get(11),
            hp: row.get(12),
            max_hp: row.get(13),
            equipped_tool,
            carrying,
            inventory,
            directive: row.get(18),
            path: std::collections::VecDeque::new(),
            task: crate::grid::substrate::rim_sim::PendingTask::None,
            activity_tag: row.get(19),
            pop_text: None,
            cooldown_ticks: 0,
            last_active_unix: row.get(20),
            hunger,
            thirst,
            stamina,
            magnesium,
            equipped_hat,
            equipped_pack,
            known_by,
            practice_unarmed: 0,
            practice_blade: 0,
            practice_blunt: 0,
            craft_harvest: 0,
            craft_forge: 0,
            craft_culinary: 0,
            craft_wayfare: 0,
            anatomy_winged: 0,
            anatomy_hoofed: 0,
            injury_part: None,
            injury_ticks: 0,
            downed_ticks: 0,
            caravan_leg: 0,
            wet_ticks: 0,
            recent_diary: std::collections::VecDeque::new(),
            civic: Default::default(),
        };
        actor.apply_phase_json(&phase_raw);
        out.push(actor);
    }
    Ok(out)
}

/// 原子交易寫入 2D 地圖髒格覆寫與人物狀態，並同步玩家 `entities.grid_x/grid_y/current_activity`。
pub fn load_economy_book(
    pool: &DbPool,
) -> Result<crate::grid::substrate::rim_economy::RimEconomyBook, String> {
    let mut book = crate::grid::substrate::rim_economy::RimEconomyBook::default();
    let mut conn = pool.get().map_err(|e| e.to_string())?;
    let rows = conn
        .query(
            "SELECT vault_id, vault_mg, hunting_pressure FROM rim_settlement_vault ORDER BY vault_id ASC",
            &[],
        )
        .map_err(|e| e.to_string())?;
    for r in rows {
        let vid: i16 = r.get(0);
        let mg: i64 = r.get(1);
        let hp: i32 = r.get(2);
        if (0..=1).contains(&vid) {
            book.vault_mg[vid as usize] = mg.clamp(0, i64::from(u32::MAX)) as u32;
            book.hunting_pressure = book
                .hunting_pressure
                .max(hp.clamp(0, i32::from(u16::MAX)) as u16);
        }
    }
    Ok(book)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OverlayRowState {
    gx: i32,
    gy: i32,
    cleared_natural: bool,
    st_json: Option<String>,
    bp_json: Option<String>,
    it_json: Option<String>,
    eco_i16: i16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ActorRowState {
    actor_id_i32: i32,
    entity_id: Option<String>,
    glyph: String,
    name: String,
    gender: &'static str,
    soul_seed: i64,
    role_tag: String,
    faction_json: String,
    px_bits: u32,
    py_bits: u32,
    facing_bits: u32,
    hp: i32,
    max_hp: i32,
    tool_json: Option<String>,
    carry_json: Option<String>,
    inv_json: String,
    autopilot: bool,
    directive: String,
    activity_tag: String,
    last_active_unix: i64,
    hunger_i16: i16,
    thirst_i16: i16,
    stamina_i16: i16,
    mag_i32: i32,
    equipped_hat: bool,
    equipped_pack: bool,
    known_json: String,
    phase_json: String,
}

#[derive(Clone, Debug, Default)]
struct LastFlushedRimSnapshot {
    overlays: HashMap<(i32, i32), OverlayRowState>,
    actors: HashMap<String, ActorRowState>,
    entities: HashMap<String, (i32, i32, String)>,
    vaults: [(i64, i32); 2],
}

fn last_flushed_cache() -> &'static Mutex<Option<LastFlushedRimSnapshot>> {
    static CACHE: OnceLock<Mutex<Option<LastFlushedRimSnapshot>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn build_snapshot_state(
    overlays: &HashMap<(i32, i32), MicroCellOverlay>,
    actors: &[RimActor],
    economy: &crate::grid::substrate::rim_economy::RimEconomyBook,
) -> LastFlushedRimSnapshot {
    let mut next_overlays = HashMap::with_capacity(overlays.len());
    for (&pos, ov) in overlays {
        if ov.is_pristine() {
            continue;
        }
        let ((gx, gy), _) = micro_to_macro(pos.0, pos.1);
        next_overlays.insert(
            pos,
            OverlayRowState {
                gx,
                gy,
                cleared_natural: ov.cleared_natural,
                st_json: ov.structure.and_then(|s| serde_json::to_string(&s).ok()),
                bp_json: ov.blueprint.and_then(|b| serde_json::to_string(&b).ok()),
                it_json: ov.ground_item.and_then(|i| serde_json::to_string(&i).ok()),
                eco_i16: ov.eco_ticks.min(i16::MAX as u16) as i16,
            },
        );
    }

    let mut next_actors = HashMap::with_capacity(actors.len());
    let mut next_entities = HashMap::new();
    for a in actors {
        let key = if a.actor_key.is_empty() {
            a.code.clone()
        } else {
            a.actor_key.clone()
        };
        let row = ActorRowState {
            actor_id_i32: i32::try_from(a.id).unwrap_or(0),
            entity_id: a.entity_id.clone(),
            glyph: a.glyph.clone(),
            name: a.name.clone(),
            gender: if a.gender == "F" { "F" } else { "M" },
            soul_seed: a.soul_seed,
            role_tag: a.role_tag.clone(),
            faction_json: serde_json::to_string(&a.faction)
                .unwrap_or_else(|_| "\"settler\"".into()),
            px_bits: a.px.to_bits(),
            py_bits: a.py.to_bits(),
            facing_bits: a.facing_rad.to_bits(),
            hp: a.hp,
            max_hp: a.max_hp,
            tool_json: a.equipped_tool.and_then(|t| serde_json::to_string(&t).ok()),
            carry_json: a.carrying.and_then(|c| serde_json::to_string(&c).ok()),
            inv_json: serde_json::to_string(&a.inventory).unwrap_or_else(|_| "[]".into()),
            autopilot: a.autopilot,
            directive: a.directive.clone(),
            activity_tag: a.activity_tag.clone(),
            last_active_unix: a.last_active_unix,
            hunger_i16: i16::from(a.hunger.min(100)),
            thirst_i16: i16::from(a.thirst.min(100)),
            stamina_i16: i16::from(a.stamina.min(100)),
            mag_i32: i32::try_from(a.magnesium).unwrap_or(i32::MAX),
            equipped_hat: a.equipped_hat,
            equipped_pack: a.equipped_pack,
            known_json: serde_json::to_string(&a.known_by).unwrap_or_else(|_| "[]".into()),
            phase_json: a.phase_json(),
        };
        if let Some(pid) = a.entity_id.as_ref() {
            let (gx, gy) = a.micro_pos();
            next_entities.insert(pid.clone(), (gx, gy, a.activity_tag.clone()));
        }
        next_actors.insert(key, row);
    }

    let pressure_i32 = i32::from(economy.hunting_pressure);
    let next_vaults = [
        (i64::from(economy.vault_mg[0]), pressure_i32),
        (i64::from(economy.vault_mg[1]), pressure_i32),
    ];

    LastFlushedRimSnapshot {
        overlays: next_overlays,
        actors: next_actors,
        entities: next_entities,
        vaults: next_vaults,
    }
}

pub fn flush_snapshot(
    pool: &DbPool,
    overlays: &HashMap<(i32, i32), MicroCellOverlay>,
    actors: &[RimActor],
    economy: &crate::grid::substrate::rim_economy::RimEconomyBook,
) -> Result<(), String> {
    let next = build_snapshot_state(overlays, actors, economy);
    let prev = last_flushed_cache()
        .lock()
        .ok()
        .and_then(|guard| guard.clone());

    let mut dirty_overlays: Vec<(&(i32, i32), &OverlayRowState)> = Vec::new();
    let mut deleted_overlays: Vec<(i32, i32)> = Vec::new();
    let mut dirty_actors: Vec<(&String, &ActorRowState)> = Vec::new();
    let mut deleted_actors: Vec<String> = Vec::new();
    let mut dirty_entities: Vec<(&String, &(i32, i32, String))> = Vec::new();
    let mut dirty_vaults: Vec<usize> = Vec::new();

    match prev.as_ref() {
        Some(prev_snap) => {
            for (pos, row) in &next.overlays {
                if prev_snap.overlays.get(pos) != Some(row) {
                    dirty_overlays.push((pos, row));
                }
            }
            for &pos in prev_snap.overlays.keys() {
                if !next.overlays.contains_key(&pos) {
                    deleted_overlays.push(pos);
                }
            }
            for (key, row) in &next.actors {
                if prev_snap.actors.get(key) != Some(row) {
                    dirty_actors.push((key, row));
                }
            }
            for key in prev_snap.actors.keys() {
                if !next.actors.contains_key(key) {
                    deleted_actors.push(key.clone());
                }
            }
            for (pid, ent) in &next.entities {
                if prev_snap.entities.get(pid) != Some(ent) {
                    dirty_entities.push((pid, ent));
                }
            }
            for vid in 0..=1 {
                if prev_snap.vaults[vid] != next.vaults[vid] {
                    dirty_vaults.push(vid);
                }
            }
            if dirty_overlays.is_empty()
                && deleted_overlays.is_empty()
                && dirty_actors.is_empty()
                && deleted_actors.is_empty()
                && dirty_entities.is_empty()
                && dirty_vaults.is_empty()
            {
                return Ok(());
            }
        }
        None => {
            for (pos, row) in &next.overlays {
                dirty_overlays.push((pos, row));
            }
            for (key, row) in &next.actors {
                dirty_actors.push((key, row));
            }
            for (pid, ent) in &next.entities {
                dirty_entities.push((pid, ent));
            }
            dirty_vaults.extend([0, 1]);
        }
    }

    let mut conn = pool.get().map_err(|e| e.to_string())?;
    let mut tx = conn.transaction().map_err(|e| e.to_string())?;

    if prev.is_none() {
        // 首次冷啟對帳：清理已回歸原生狀態之微格與已離線／退役角色
        let existing_cells = tx
            .query("SELECT mx, my FROM rim_micro_overlay", &[])
            .map_err(|e| e.to_string())?;
        for r in existing_cells {
            let pos = (r.get::<_, i32>(0), r.get::<_, i32>(1));
            if !next.overlays.contains_key(&pos) {
                deleted_overlays.push(pos);
            }
        }
        let existing_actors = tx
            .query("SELECT actor_key FROM rim_actor_state", &[])
            .map_err(|e| e.to_string())?;
        let active_keys: HashSet<&str> = next.actors.keys().map(String::as_str).collect();
        for r in existing_actors {
            let k: String = r.get(0);
            if !active_keys.contains(k.as_str()) {
                deleted_actors.push(k);
            }
        }
    }

    for pos in deleted_overlays {
        tx.execute(
            "DELETE FROM rim_micro_overlay WHERE mx = $1 AND my = $2",
            &[&pos.0, &pos.1],
        )
        .map_err(|e| e.to_string())?;
    }

    for (&(mx, my), ov) in dirty_overlays {
        tx.execute(
            "INSERT INTO rim_micro_overlay (mx, my, gx, gy, cleared_natural, structure, blueprint_json, ground_item_json, eco_ticks, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, now())
             ON CONFLICT (mx, my) DO UPDATE SET
               gx = EXCLUDED.gx,
               gy = EXCLUDED.gy,
               cleared_natural = EXCLUDED.cleared_natural,
               structure = EXCLUDED.structure,
               blueprint_json = EXCLUDED.blueprint_json,
               ground_item_json = EXCLUDED.ground_item_json,
               eco_ticks = EXCLUDED.eco_ticks,
               updated_at = now()
             WHERE rim_micro_overlay.gx IS DISTINCT FROM EXCLUDED.gx
                OR rim_micro_overlay.gy IS DISTINCT FROM EXCLUDED.gy
                OR rim_micro_overlay.cleared_natural IS DISTINCT FROM EXCLUDED.cleared_natural
                OR rim_micro_overlay.structure IS DISTINCT FROM EXCLUDED.structure
                OR rim_micro_overlay.blueprint_json IS DISTINCT FROM EXCLUDED.blueprint_json
                OR rim_micro_overlay.ground_item_json IS DISTINCT FROM EXCLUDED.ground_item_json
                OR rim_micro_overlay.eco_ticks IS DISTINCT FROM EXCLUDED.eco_ticks",
            &[
                &mx,
                &my,
                &ov.gx,
                &ov.gy,
                &ov.cleared_natural,
                &ov.st_json,
                &ov.bp_json,
                &ov.it_json,
                &ov.eco_i16,
            ],
        )
        .map_err(|e| e.to_string())?;
    }

    for (key, a) in dirty_actors {
        let px = f32::from_bits(a.px_bits);
        let py = f32::from_bits(a.py_bits);
        let facing_rad = f32::from_bits(a.facing_bits);
        tx.execute(
            "INSERT INTO rim_actor_state (
                actor_key, actor_id, entity_id, glyph, name, gender, soul_seed, role_tag,
                faction, px, py, facing_rad, hp, max_hp, equipped_tool, carrying_json,
                inventory_json, autopilot, directive, activity_tag, last_active_unix,
                hunger, thirst, stamina, magnesium, equipped_hat, equipped_pack, known_by_json,
                phase_json, updated_at
             ) VALUES (
                $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,
                $22,$23,$24,$25,$26,$27,$28,$29, now()
             )
             ON CONFLICT (actor_key) DO UPDATE SET
                actor_id = EXCLUDED.actor_id,
                entity_id = EXCLUDED.entity_id,
                glyph = EXCLUDED.glyph,
                name = EXCLUDED.name,
                gender = EXCLUDED.gender,
                soul_seed = EXCLUDED.soul_seed,
                role_tag = EXCLUDED.role_tag,
                faction = EXCLUDED.faction,
                px = EXCLUDED.px,
                py = EXCLUDED.py,
                facing_rad = EXCLUDED.facing_rad,
                hp = EXCLUDED.hp,
                max_hp = EXCLUDED.max_hp,
                equipped_tool = EXCLUDED.equipped_tool,
                carrying_json = EXCLUDED.carrying_json,
                inventory_json = EXCLUDED.inventory_json,
                autopilot = EXCLUDED.autopilot,
                directive = EXCLUDED.directive,
                activity_tag = EXCLUDED.activity_tag,
                last_active_unix = EXCLUDED.last_active_unix,
                hunger = EXCLUDED.hunger,
                thirst = EXCLUDED.thirst,
                stamina = EXCLUDED.stamina,
                magnesium = EXCLUDED.magnesium,
                equipped_hat = EXCLUDED.equipped_hat,
                equipped_pack = EXCLUDED.equipped_pack,
                known_by_json = EXCLUDED.known_by_json,
                phase_json = EXCLUDED.phase_json,
                updated_at = now()
             WHERE rim_actor_state.actor_id IS DISTINCT FROM EXCLUDED.actor_id
                OR rim_actor_state.entity_id IS DISTINCT FROM EXCLUDED.entity_id
                OR rim_actor_state.glyph IS DISTINCT FROM EXCLUDED.glyph
                OR rim_actor_state.name IS DISTINCT FROM EXCLUDED.name
                OR rim_actor_state.gender IS DISTINCT FROM EXCLUDED.gender
                OR rim_actor_state.soul_seed IS DISTINCT FROM EXCLUDED.soul_seed
                OR rim_actor_state.role_tag IS DISTINCT FROM EXCLUDED.role_tag
                OR rim_actor_state.faction IS DISTINCT FROM EXCLUDED.faction
                OR rim_actor_state.px IS DISTINCT FROM EXCLUDED.px
                OR rim_actor_state.py IS DISTINCT FROM EXCLUDED.py
                OR rim_actor_state.facing_rad IS DISTINCT FROM EXCLUDED.facing_rad
                OR rim_actor_state.hp IS DISTINCT FROM EXCLUDED.hp
                OR rim_actor_state.max_hp IS DISTINCT FROM EXCLUDED.max_hp
                OR rim_actor_state.equipped_tool IS DISTINCT FROM EXCLUDED.equipped_tool
                OR rim_actor_state.carrying_json IS DISTINCT FROM EXCLUDED.carrying_json
                OR rim_actor_state.inventory_json IS DISTINCT FROM EXCLUDED.inventory_json
                OR rim_actor_state.autopilot IS DISTINCT FROM EXCLUDED.autopilot
                OR rim_actor_state.directive IS DISTINCT FROM EXCLUDED.directive
                OR rim_actor_state.activity_tag IS DISTINCT FROM EXCLUDED.activity_tag
                OR rim_actor_state.last_active_unix IS DISTINCT FROM EXCLUDED.last_active_unix
                OR rim_actor_state.hunger IS DISTINCT FROM EXCLUDED.hunger
                OR rim_actor_state.thirst IS DISTINCT FROM EXCLUDED.thirst
                OR rim_actor_state.stamina IS DISTINCT FROM EXCLUDED.stamina
                OR rim_actor_state.magnesium IS DISTINCT FROM EXCLUDED.magnesium
                OR rim_actor_state.equipped_hat IS DISTINCT FROM EXCLUDED.equipped_hat
                OR rim_actor_state.equipped_pack IS DISTINCT FROM EXCLUDED.equipped_pack
                OR rim_actor_state.known_by_json IS DISTINCT FROM EXCLUDED.known_by_json
                OR rim_actor_state.phase_json IS DISTINCT FROM EXCLUDED.phase_json",
            &[
                &key.as_str(),
                &a.actor_id_i32,
                &a.entity_id,
                &a.glyph,
                &a.name,
                &a.gender,
                &a.soul_seed,
                &a.role_tag,
                &a.faction_json,
                &px,
                &py,
                &facing_rad,
                &a.hp,
                &a.max_hp,
                &a.tool_json,
                &a.carry_json,
                &a.inv_json,
                &a.autopilot,
                &a.directive,
                &a.activity_tag,
                &a.last_active_unix,
                &a.hunger_i16,
                &a.thirst_i16,
                &a.stamina_i16,
                &a.mag_i32,
                &a.equipped_hat,
                &a.equipped_pack,
                &a.known_json,
                &a.phase_json,
            ],
        )
        .map_err(|e| e.to_string())?;
    }

    for (pid, (gx, gy, activity_tag)) in dirty_entities {
        tx.execute(
            "UPDATE entities
             SET grid_x = $2, grid_y = $3, current_activity = $4
             WHERE id = $1
               AND (grid_x IS DISTINCT FROM $2
                    OR grid_y IS DISTINCT FROM $3
                    OR current_activity IS DISTINCT FROM $4)",
            &[&pid.as_str(), gx, gy, activity_tag],
        )
        .map_err(|e| e.to_string())?;
    }

    for k in deleted_actors {
        tx.execute("DELETE FROM rim_actor_state WHERE actor_key = $1", &[&k])
            .map_err(|e| e.to_string())?;
    }

    for vid in dirty_vaults {
        let vid_i16 = vid as i16;
        let (vmg_i64, pressure_i32) = next.vaults[vid];
        tx.execute(
            "INSERT INTO rim_settlement_vault (vault_id, vault_mg, hunting_pressure, updated_at)
             VALUES ($1, $2, $3, now())
             ON CONFLICT (vault_id) DO UPDATE SET
               vault_mg = EXCLUDED.vault_mg,
               hunting_pressure = EXCLUDED.hunting_pressure,
               updated_at = now()
             WHERE rim_settlement_vault.vault_mg IS DISTINCT FROM EXCLUDED.vault_mg
                OR rim_settlement_vault.hunting_pressure IS DISTINCT FROM EXCLUDED.hunting_pressure",
            &[&vid_i16, &vmg_i64, &pressure_i32],
        )
        .map_err(|e| e.to_string())?;
    }

    tx.commit().map_err(|e| e.to_string())?;
    if let Ok(mut guard) = last_flushed_cache().lock() {
        *guard = Some(next);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::substrate::rim_economy::RimEconomyBook;

    #[test]
    fn snapshot_state_skips_pristine_and_detects_overlay_and_vault_changes() {
        let mut overlays = HashMap::new();
        overlays.insert((1, 2), MicroCellOverlay::default()); // pristine -> ignored
        let mut built = MicroCellOverlay::default();
        built.cleared_natural = true;
        overlays.insert((3, 4), built.clone());

        let mut econ = RimEconomyBook::default();
        let s1 = build_snapshot_state(&overlays, &[], &econ);
        let s2 = build_snapshot_state(&overlays, &[], &econ);
        assert_eq!(s1.overlays.len(), 1);
        assert_eq!(s1.overlays, s2.overlays);
        assert_eq!(s1.vaults, s2.vaults);

        // Mutate vault & overlay -> must produce unequal snapshot rows
        econ.vault_mg[0] += 5;
        built.eco_ticks = 7;
        overlays.insert((3, 4), built);
        let s3 = build_snapshot_state(&overlays, &[], &econ);
        assert_ne!(s1.overlays, s3.overlays);
        assert_ne!(s1.vaults, s3.vaults);
    }
}
