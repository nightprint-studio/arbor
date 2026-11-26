//! The tools built on fulcrum that need **no game**: the numbers of a map file (`map_scheda`, `map_percorso`) and
//! the analysis of a PNG on disk (`image_analyze`). They read files with fulcrum's map scan and image
//! operations, so they exist only with the `fulcrum` feature — `mod.rs` compiles this file under it, and with
//! it off the handlers are simply not registered (an MCP client never sees them).

use bennu_core::prelude::BennuState;
use bennu_link::prelude::{ImageAnalyzeArgs, MapPercorsoArgs, MapSchedaArgs};
use serde_json::Value;

/// Resolve a map path the caller gave: scope-checked inside `root` when it names one, as it is otherwise.
fn scoped_map_path(root: Option<&str>, path: &str) -> Result<String, String> {
    match root.map(str::trim).filter(|r| !r.is_empty()) {
        Some(root) => crate::project_paths::in_root(root, path),
        None => Ok(path.to_string()),
    }
}

/// **The numbers of a map FILE, instead of an isometric photo of it** (no game needed): size, blocks by type and by
/// layer, the height profile, enclosed voids, the marks (`start`, `checkpoint:3`…) with their positions, the props with
/// their cells, unknown block names, and one sentence ("track 293×33×9, 30% mossy_cobblestone, 9 segni, nessun blocco
/// sconosciuto"). With `compare` (another map, or a summary saved earlier) it answers what changed from `path` to it:
/// blocks by type, layers, marks moved or added, props. Reads the `.fmap.ron` (or the source next to a cooked `.fmap`).
/// The same shape as `bevy_game_region`, so a map and the live world built from it can be compared.
#[arbor_rpc::handler(mcp(
    name = "map_scheda",
    title = "Numbers of a map file: size, blocks, heights, voids, marks (instead of a photo)",
    safety = read,
))]
async fn bennu_map_scheda(_ctx: &BennuState, args: MapSchedaArgs) -> Result<Value, String> {
    let mut args = args;
    args.path = scoped_map_path(args.root.as_deref(), &args.path)?;
    if let Some(other) = args.compare.clone().filter(|c| !c.trim().is_empty()) {
        args.compare = Some(scoped_map_path(args.root.as_deref(), &other)?);
    }
    tokio::task::spawn_blocking(move || bennu_link::prelude::map_scheda(&args))
        .await
        .map_err(|e| format!("the map task failed: {e}"))?
}

/// **Can the player walk from A to B on this map? — without playing it.** Uses the game's body (jump 1.26 blocks, a
/// running jump reaches 3.7 on level ground, a 0.6 step, 1.8 tall; override with `jump`, `run`, `step`, `pad`) and the
/// map file's blocks: from a mark or a position to a mark or a chain (`checkpoint:*+finish`). The answer is
/// `reachable` per leg, the polyline, the steps that are jumps with their **margin** ("gap 3.61 of 3.70"), the
/// three tightest ones, and — when it fails — the **impossible steps**: which pair of cells, what is wrong (jump too
/// long by x, too high by y), the blocks at both ends (a launcher like `bouncy` explains a step the model cannot
/// do), or the nearest point reached when nothing connects. The proof an obby or a parkour map needs. Pass `polyline` for
/// the route as points too (half the bytes of a long route). Not modelled: the run-up, ceilings over the arc, moving
/// blocks, launchers.
#[arbor_rpc::handler(mcp(
    name = "map_percorso",
    title = "Is a map walkable from A to B? Impossible steps, tightest jumps (instead of playing it)",
    safety = read,
))]
async fn bennu_map_percorso(_ctx: &BennuState, args: MapPercorsoArgs) -> Result<Value, String> {
    let mut args = args;
    args.path = scoped_map_path(args.root.as_deref(), &args.path)?;
    tokio::task::spawn_blocking(move || bennu_link::prelude::map_percorso(&args))
        .await
        .map_err(|e| format!("the map task failed: {e}"))?
}

/// The same operations as `bevy_game_analyze` (`stats`, `palette`, `count`, `bbox`, `edges`, `grid`, `thumb`,
/// `diff`), on a **PNG file** instead of the live screen — for the pictures a tool already saved (a Studio
/// `ui shot`, a `mappa foto`, an earlier screenshot) so you can interrogate them **without reading them**. With
/// `root` the file is a path inside that project (scope-checked); without, an absolute `.png` in the temporary
/// folder. Needs no running game; a `ui:` region is refused (it names a node of a live game).
#[arbor_rpc::handler(mcp(
    name = "image_analyze",
    title = "Analyse a PNG file (statistics, palette, edges, diff) without reading the image",
    safety = read,
))]
async fn bennu_image_analyze(_ctx: &BennuState, args: ImageAnalyzeArgs) -> Result<Value, String> {
    let file = match args.root.as_deref().filter(|r| !r.trim().is_empty()) {
        Some(root) => std::path::PathBuf::from(crate::project_paths::in_root(root, &args.file)?),
        None => bennu_link::prelude::scratch_path(&args.file)?,
    };
    let detail = bennu_link::prelude::Detail::parse(args.detail.as_deref())?;
    let ops = bennu_link::prelude::parse_ops(&args.ops, args.region.as_deref())?;
    let ops_for_answer = ops.clone();
    let results = tokio::task::spawn_blocking(move || bennu_link::prelude::analyze_file(&file, &ops))
        .await
        .map_err(|e| format!("the analysis task failed: {e}"))??;
    Ok(bennu_link::prelude::results_json(&ops_for_answer, &results, detail))
}
