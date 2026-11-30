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
    /// The order of that call's message in the parent, when found: where a
    /// search hit inside the subagent opens it (D-80).
    pub call_order: Option<u64>,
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
        let Some(parent) = self.session_row(source, id)? else {
            return Ok(None);
        };
        let mut statement = self.conn.prepare_cached(
            "SELECT session_id, spawned_by, agent_type, agent_description,
                (SELECT count(*) FROM messages
                    WHERE messages.session_id = sessions.id AND author <> 'context'),
                agent_task
            FROM sessions
            WHERE source = ?1 AND parent_session_id = ?2 AND kind = 'subagent'
            ORDER BY started, session_id",
        )?;
        let mut children = statement
            .query_map(params![source.id(), id], |row| {
                Ok((
                    SubagentSummary {
                        id: row.get(0)?,
                        call_id: row.get(1)?,
                        call_order: None,
                        agent_type: row.get(2)?,
                        description: row.get(3)?,
                        messages: row.get(4)?,
                    },
                    row.get::<_, Option<String>>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if children.is_empty() {
            return Ok(Some(Vec::new()));
        }
        let calls = self.spawning_calls(parent)?;
        for (child, task) in &mut children {
            // Codex names a subagent by the task its spawning call returned,
            // not by the call's id.
            if child.call_id.is_none() {
                child.call_id = task
                    .as_ref()
                    .and_then(|task| calls.tasks.get(task).cloned());
            }
            child.call_order = child
                .call_id
                .as_ref()
                .and_then(|call| calls.orders.get(call).copied());
        }
        Ok(Some(children.into_iter().map(|(child, _)| child).collect()))
    }

    /// The subagent-spawning calls in a session: each call's message order
    /// by its id, and the task name each returned, as Codex's `spawn_agent`
    /// does (`{"task_name": …}`), mapped to the call's id.
    fn spawning_calls(&self, session_row: i64) -> Result<SpawningCalls, DbError> {
        let mut statement = self.conn.prepare_cached(select_messages!(
            "WHERE session_id = ?1 AND kind = 'toolCall' ORDER BY ord"
        ))?;
        let mut calls = SpawningCalls::default();
        for message in read_messages(statement.query([session_row])?)? {
            let MessageKind::ToolCall(call) = message.kind else {
                continue;
            };
            if call.name != ToolName::Agent {
                continue;
            }
            if let Some(task) = task_of(&call) {
                calls.tasks.insert(task, call.call_id.clone());
            }
            calls.orders.insert(call.call_id, message.order);
        }
        Ok(calls)
    }
}

/// A session's subagent-spawning calls (see [`Index::spawning_calls`]).
#[derive(Default)]
struct SpawningCalls {
    orders: HashMap<String, u64>,
    tasks: HashMap<String, String>,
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
    use crate::test_support::{Corpus, expected_sessions, indexed_corpus};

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
    fn each_subagent_names_the_order_of_its_spawning_call_in_its_parent() {
        let (_corpus, _data, index) = indexed_corpus();
        for (source, parent) in [
            ("claudeCode", "c1a0de00-0000-4000-8000-000000000001"),
            ("codex", "c0de0000-0000-7000-8000-000000000001"),
        ] {
            let source = Source::from(source.to_owned());
            let row = index.session_row(&source, parent).unwrap().unwrap();
            let messages = index.messages(row).unwrap();
            for child in index.subagents(&source, parent).unwrap().unwrap() {
                let order = child.call_order.expect("its call is found");
                let call = messages
                    .iter()
                    .find(|message| message.order == order)
                    .unwrap();
                match &call.kind {
                    MessageKind::ToolCall(call) => {
                        assert_eq!(Some(&call.call_id), child.call_id.as_ref());
                    }
                    other => panic!("not a call: {other:?}"),
                }
            }
        }
    }

    #[test]
    fn a_list_rows_subagent_count_is_the_subagents_its_transcript_opens() {
        let (_corpus, _data, index) = indexed_corpus();
        let rows = index
            .session_page(SessionFilter::Everything, None, 0, 100, &Default::default())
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
        let corpus = Corpus::new();
        let folder = corpus.claude().join(
            "projects/-tmp-claudex-fixtures-quartz-app/\
             c1a0de00-0000-4000-8000-000000000001/subagents",
        );
        std::fs::remove_file(folder.join("agent-ac0ffee0000000002.jsonl")).unwrap();
        let (_data, index) = corpus.indexed();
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
