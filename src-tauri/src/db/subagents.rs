//! The subagents a session started, each tied to the tool call that spawned
//! it, so the call's chip can open its transcript in place (US-11, D-80).

use std::collections::HashMap;

use rusqlite::params;
use serde::Serialize;

use super::{DbError, Index, read_messages, select_messages};
use crate::model::{MessageKind, Source, ToolCall, ToolName};

/// A subagent as the chip of its spawning call names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SubagentSummary {
    /// Its session's id, in its parent's source.
    pub id: String,
    /// The id of the call in the parent that spawned it, when found.
    pub call_id: Option<String>,
    /// The sort of agent, as the source names it.
    pub agent_type: Option<String>,
    /// What it was asked to do, or its name, in a line.
    pub description: Option<String>,
    /// How many messages from the person and the agent its transcript holds.
    pub messages: u32,
}

impl Index {
    /// The subagents the session `id` from `source` started, in the order
    /// they started, each with the call that spawned it. `None` when the
    /// session is not indexed.
    pub fn subagents(
        &self,
        source: &Source,
        id: &str,
    ) -> Result<Option<Vec<SubagentSummary>>, DbError> {
        let Some(parent) = self.session(source, id)? else {
            return Ok(None);
        };
        let mut statement = self.conn.prepare_cached(
            "SELECT id, session_id, spawned_by, agent_task, agent_type, agent_description
            FROM sessions
            WHERE source = ?1 AND parent_session_id = ?2 AND kind = 'subagent'
            ORDER BY started, session_id",
        )?;
        let children = statement
            .query_map(params![source.id(), id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<String>>(3)?,
                    SubagentSummary {
                        id: row.get(1)?,
                        call_id: row.get(2)?,
                        agent_type: row.get(4)?,
                        description: row.get(5)?,
                        messages: 0,
                    },
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        // Codex names a subagent by the task its spawning call returned, not
        // by the call's id: read those calls only when one needs it.
        let tasks = if children
            .iter()
            .any(|(_, task, child)| child.call_id.is_none() && task.is_some())
        {
            self.spawn_tasks(parent.row_id)?
        } else {
            HashMap::new()
        };
        let mut subagents = Vec::with_capacity(children.len());
        for (row, task, mut child) in children {
            if child.call_id.is_none() {
                child.call_id = task.and_then(|task| tasks.get(&task).cloned());
            }
            child.messages = self.conversation_count(row)?;
            subagents.push(child);
        }
        Ok(Some(subagents))
    }

    /// How many messages from the person and the agent a session holds.
    fn conversation_count(&self, session_row: i64) -> Result<u32, DbError> {
        let count = self
            .conn
            .prepare_cached(
                "SELECT count(*) FROM messages WHERE session_id = ?1 AND author <> 'context'",
            )?
            .query_row([session_row], |row| row.get(0))?;
        Ok(count)
    }

    /// The task name each subagent-spawning call in a session returned, as
    /// Codex's `spawn_agent` does (`{"task_name": …}`), mapped to the call's
    /// id.
    fn spawn_tasks(&self, session_row: i64) -> Result<HashMap<String, String>, DbError> {
        let mut statement = self.conn.prepare_cached(select_messages!(
            "WHERE session_id = ?1 AND kind = 'toolCall' ORDER BY ord"
        ))?;
        let calls = read_messages(statement.query([session_row])?)?;
        Ok(calls
            .into_iter()
            .filter_map(|message| match message.kind {
                MessageKind::ToolCall(call) if call.name == ToolName::Agent => {
                    Some((task_of(&call)?, call.call_id))
                }
                _ => None,
            })
            .collect())
    }
}

/// The task name a spawning call returned, if its output names one.
fn task_of(call: &ToolCall) -> Option<String> {
    let output = call.output.as_ref()?;
    let value: serde_json::Value = serde_json::from_str(&output.text).ok()?;
    value.get("task_name")?.as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::SessionFilter;
    use crate::test_support::{
        copy_tree, expected_sessions, fixture_repos, fixtures, indexed_corpus, temp_index,
    };

    fn subagents(index: &Index, source: &str, id: &str) -> Vec<SubagentSummary> {
        index
            .subagents(&Source::from(source.to_owned()), id)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn each_subagent_is_tied_to_the_call_that_spawned_it() {
        let (_corpus, _data, index) = indexed_corpus();
        for figure in expected_sessions(None) {
            if figure["kind"] != "subagent" {
                continue;
            }
            let source = figure["source"].as_str().unwrap();
            let parent = figure["parent"].as_str().unwrap();
            let found = subagents(&index, source, parent);
            let child = found
                .iter()
                .find(|child| child.id == figure["id"])
                .unwrap_or_else(|| panic!("{} is listed", figure["key"]));
            assert!(child.call_id.is_some(), "{} has its call", figure["key"]);
            let shown = figure["messages"]["person"].as_u64().unwrap()
                + figure["messages"]["agent"].as_u64().unwrap();
            assert_eq!(u64::from(child.messages), shown, "{}", figure["key"]);
        }

        let main = subagents(&index, "claudeCode", "c1a0de00-0000-4000-8000-000000000001");
        assert_eq!(
            main.iter()
                .map(|child| child.call_id.as_deref().unwrap())
                .collect::<Vec<_>>(),
            [
                "toolu_01FX01000000000000000016",
                "toolu_01FX01000000000000000019"
            ]
        );
        assert_eq!(main[0].agent_type.as_deref(), Some("general-purpose"));
        assert_eq!(
            main[0].description.as_deref(),
            Some("Survey ranking call sites")
        );
        let codex = subagents(&index, "codex", "c0de0000-0000-7000-8000-000000000001");
        assert_eq!(codex.len(), 1);
        assert_eq!(codex[0].call_id.as_deref(), Some("call_FX0100000000000007"));
        // Two levels deep: the subagent's own subagent.
        let nested = subagents(&index, "codex", &codex[0].id);
        assert_eq!(nested.len(), 1);
        assert_eq!(
            nested[0].call_id.as_deref(),
            Some("call_FX0200000000000003")
        );
    }

    #[test]
    fn a_list_rows_subagent_count_is_the_subagents_its_transcript_opens() {
        let (_corpus, _data, index) = indexed_corpus();
        let rows = index
            .session_page(SessionFilter::Everything, None, 0, 100)
            .unwrap()
            .rows;
        for row in rows {
            let reachable = subagents(&index, row.source.id(), &row.id)
                .iter()
                .filter(|child| child.call_id.is_some())
                .count();
            assert_eq!(row.subagents as usize, reachable, "{}", row.id);
        }
    }

    #[test]
    fn a_subagent_whose_transcript_is_missing_is_not_listed() {
        fixture_repos();
        let corpus = tempfile::tempdir().unwrap();
        copy_tree(&fixtures().join("claude"), &corpus.path().join("claude"));
        let folder = corpus.path().join(
            "claude/projects/-tmp-claudex-fixtures-quartz-app/\
             c1a0de00-0000-4000-8000-000000000001/subagents",
        );
        std::fs::remove_file(folder.join("agent-ac0ffee0000000002.jsonl")).unwrap();
        let mut env = crate::indexer::stores::Environment::default();
        env.vars.insert(
            crate::indexer::stores::CLAUDE_CONFIG_DIR.into(),
            corpus.path().join("claude").into(),
        );
        env.vars.insert(
            crate::indexer::stores::CODEX_HOME.into(),
            corpus.path().join("codex").into(),
        );
        let (_data, mut index) = temp_index();
        crate::indexer::index_stores(&mut index, &crate::indexer::stores::locate(&env), |_| {})
            .unwrap();
        let main = subagents(&index, "claudeCode", "c1a0de00-0000-4000-8000-000000000001");
        assert_eq!(main.len(), 1);
        assert_eq!(
            main[0].call_id.as_deref(),
            Some("toolu_01FX01000000000000000016")
        );
        assert_eq!(
            index
                .subagents(&Source::from("claudeCode".to_owned()), "nope")
                .unwrap(),
            None
        );
    }
}
