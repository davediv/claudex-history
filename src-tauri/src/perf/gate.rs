//! What the release gate (`bun run gate`, TEST-P5-002) needs from the core
//! before it opens the built app, done here so it goes through the core's
//! own code: not part of any default test run.
//!
//! - `CLAUDEX_GATE_STORES=<folder>` copies the fixture stores to
//!   `<folder>/claude` and `<folder>/codex` and adds a synthetic library of
//!   `CLAUDEX_GATE_GB` to them, its 30 MB transcript included, so the app
//!   has a first index to do while it is watched; and fills
//!   `CLAUDEX_GATE_EXTRA`, when set, as a folder read beside them. It prints
//!   `gate: expect <n> sessions in <b> bytes`: how many sessions the app must
//!   end with, and the bytes of the library it reads.
//! - `CLAUDEX_GATE_DATA=<folder>` makes the app's data folder there, or
//!   keeps the one there, with the first run done, the extra folder read
//!   beside the stores, and the update check on only when
//!   `CLAUDEX_GATE_UPDATE_CHECK=1`: the check runs at launch, so it must be
//!   off before the app starts. `CLAUDEX_GATE_REBUILD=1` asks for a rebuild,
//!   which the app does at its next launch.

use std::path::PathBuf;

use serde_json::json;

use super::{GB, flag, library, var};
use crate::db::Index;
use crate::test_support::{
    copy_fixture_stores, expected_sessions, fill_flat_backup, fixture_repos,
};

#[test]
#[ignore = "the release gate's preparation; run by `bun run gate`"]
fn prepare() {
    let extra = var("CLAUDEX_GATE_EXTRA");
    if let Some(stores) = var("CLAUDEX_GATE_STORES").map(PathBuf::from) {
        fixture_repos();
        copy_fixture_stores(&stores);
        let gigabytes: f64 = var("CLAUDEX_GATE_GB")
            .and_then(|value| value.parse().ok())
            .expect("CLAUDEX_GATE_GB, the library's size in GB");
        let made = library::generate(&stores, (gigabytes * GB) as u64, 3, true);
        let mut sessions = expected_sessions(None).len() as u64
            + made.claude_sessions
            + made.subagents
            + made.codex_rollouts;
        if let Some(extra) = &extra {
            std::fs::create_dir_all(extra).expect("create the extra folder");
            fill_flat_backup(extra.as_ref());
            // Its other rollout is one the store holds, kept once (D-75).
            sessions += 1;
        }
        println!(
            "gate: expect {sessions} sessions in {} bytes",
            made.bytes_read
        );
    }
    if let Some(data) = var("CLAUDEX_GATE_DATA").map(PathBuf::from) {
        std::fs::create_dir_all(&data).expect("create the data folder");
        let mut index = Index::open_in(&data).expect("open the index");
        let mut settings = json!({
            "firstRunDone": true,
            "updateCheck": flag("CLAUDEX_GATE_UPDATE_CHECK"),
        });
        if let Some(extra) = extra {
            settings["extraFolders"] = json!([extra]);
        }
        index
            .update_settings(settings.as_object().unwrap())
            .expect("write the settings");
        if flag("CLAUDEX_GATE_REBUILD") {
            index.reread_all().expect("ask for a rebuild");
        }
    }
}
