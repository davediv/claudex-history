//! Sessions: one conversation with an agent, whichever source recorded it.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use super::{Author, Message, MessageKind, Timestamp, TitleCandidates, Usage};

/// The product a session was read from, named by a stable id such as
/// `claudeCode` or `codex`.
///
/// Each reader declares its own source, so adding a source changes nothing
/// here (D-30).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(transparent)]
pub struct Source(Cow<'static, str>);

impl Source {
    /// The source with the stable id `id`, for a reader to declare as a
    /// constant.
    pub const fn new(id: &'static str) -> Self {
        Self(Cow::Borrowed(id))
    }

    /// The source's stable id.
    pub fn id(&self) -> &str {
        &self.0
    }
}

impl From<String> for Source {
    fn from(id: String) -> Self {
        Self(Cow::Owned(id))
    }
}

/// Who started a session (D-74). The library lists Mine by default, keeps
/// Headless runs behind a filter, and opens subagents from inside their
/// parent (D-19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum SessionKind {
    /// Started by the person, from the source's CLI or desktop app.
    Mine,
    /// Started by a script or another program: print mode, an SDK,
    /// `codex exec`, MCP or a review.
    Headless,
    /// Started by an agent from inside another session; see [`SubagentLink`].
    Subagent,
}

/// What ties a subagent session to the session that started it (D-06, D-80).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SubagentLink {
    /// The id of the parent session, in the same source.
    pub parent_id: String,
    /// The `call_id` of the tool call in the parent that started it, when the
    /// source records it.
    pub spawned_by: Option<String>,
    /// The sort of agent, as the source names it.
    pub agent_type: Option<String>,
    /// What the agent was asked to do, in a line.
    pub description: Option<String>,
    /// The name its parent's spawning call gave it, when the source links
    /// the two by that name rather than by the call's id: Codex's
    /// `agent_path`, which the parent's `spawn_agent` call returns as its
    /// `task_name` (D-80).
    pub task: Option<String>,
}

/// One conversation with an agent (§5.1): what its records show about it.
///
/// A read from part-way through a file describes only the records it read;
/// [`Session::merge`] folds successive reads into one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Session {
    /// The source it was read from. With `id`, its identity (D-75).
    pub source: Source,
    /// The source's id for it.
    pub id: String,
    /// Who started it (D-74). A reader reports it whatever position it read
    /// from.
    pub kind: SessionKind,
    /// For a subagent, the session and tool call that started it; `None`
    /// otherwise.
    pub subagent: Option<SubagentLink>,
    /// What it could be called; [`Session::title`] picks one.
    pub titles: TitleCandidates,
    /// The folder it started in, which decides its project (D-107).
    pub folder: Option<String>,
    /// Every folder it recorded, in the order first seen; the starting folder
    /// comes first.
    pub folders: Vec<String>,
    /// The git branch it started on: the one its first record names.
    pub branch: Option<String>,
    /// The address of the repository's remote, when the source recorded it
    /// (Codex does). It joins a session whose folder is gone to its project
    /// (D-95).
    pub remote: Option<String>,
    /// Every model it used, in the order first seen.
    pub models: Vec<String>,
    /// Every version of the source's CLI that wrote it, as its records name
    /// them, in the order first seen: a resumed session may span several.
    /// Diagnostics report them (US-44, D-96).
    pub cli_versions: Vec<String>,
    /// When its first record was written.
    pub started: Option<Timestamp>,
    /// When its last record was written.
    pub last_active: Option<Timestamp>,
    /// Its token totals, one entry per model.
    pub usage: Vec<Usage>,
}

impl Session {
    /// A session known only by its identity and kind.
    pub fn new(source: Source, id: impl Into<String>, kind: SessionKind) -> Self {
        Self {
            source,
            id: id.into(),
            kind,
            subagent: None,
            titles: TitleCandidates::default(),
            folder: None,
            folders: Vec::new(),
            branch: None,
            remote: None,
            models: Vec::new(),
            cli_versions: Vec::new(),
            started: None,
            last_active: None,
            usage: Vec::new(),
        }
    }

    /// Its title, by the one rule every source shares (D-76).
    pub fn title(&self) -> Option<String> {
        self.titles.title()
    }

    /// Records a folder the session named: the first one seen is where it
    /// started, and each is listed once.
    pub fn see_folder(&mut self, folder: &str) {
        if self.folder.is_none() {
            self.folder = Some(folder.to_owned());
        }
        list_once(&mut self.folders, folder);
    }

    /// Records a model the session used, listing each once.
    pub fn see_model(&mut self, model: &str) {
        list_once(&mut self.models, model);
    }

    /// Records a version of the source's CLI that wrote the session, listing
    /// each once.
    pub fn see_cli_version(&mut self, version: &str) {
        if !version.is_empty() {
            list_once(&mut self.cli_versions, version);
        }
    }

    /// Widens the session's span of time to include `time`.
    pub fn see_time(&mut self, time: Timestamp) {
        self.started = Some(self.started.map_or(time, |started| started.min(time)));
        self.last_active = Some(self.last_active.map_or(time, |last| last.max(time)));
    }

    /// Adds `usage` to the session's totals for its model, and records the
    /// model.
    pub fn add_usage(&mut self, usage: &Usage) {
        if let Some(model) = &usage.model {
            self.see_model(model);
        }
        match self
            .usage
            .iter_mut()
            .find(|total| total.model == usage.model)
        {
            Some(total) => total.tokens += usage.tokens,
            None => self.usage.push(usage.clone()),
        }
    }

    /// Records what `messages` show about the session: their times, their
    /// usage and its models, and the first prompt the person typed. Context
    /// is never taken for a typed prompt (D-77).
    pub fn note_messages(&mut self, messages: &[Message]) {
        for message in messages {
            if let Some(time) = message.time {
                self.see_time(time);
            }
            if let Some(usage) = &message.usage {
                self.add_usage(usage);
            }
            if self.titles.first_prompt.is_none()
                && message.author == Author::Person
                && let MessageKind::Text { text, .. } = &message.kind
                && !text.trim().is_empty()
            {
                self.titles.first_prompt = Some(text.clone());
            }
        }
    }

    /// Folds in what a later read of the same session found: its kind and
    /// subagent link as now known, the latest titles, the first prompt,
    /// starting folder, branch and remote seen earliest, every folder, model
    /// and CLI version, the widest span of time, and the sum of the usage.
    pub fn merge(&mut self, later: Session) {
        debug_assert!(
            self.source == later.source && self.id == later.id,
            "merging two different sessions"
        );
        self.kind = later.kind;
        self.subagent = later.subagent.or(self.subagent.take());
        self.titles.merge(later.titles);
        for folder in later.folder.iter().chain(&later.folders) {
            self.see_folder(folder);
        }
        self.branch = self.branch.take().or(later.branch);
        self.remote = self.remote.take().or(later.remote);
        for model in &later.models {
            self.see_model(model);
        }
        for version in &later.cli_versions {
            self.see_cli_version(version);
        }
        for time in later.started.into_iter().chain(later.last_active) {
            self.see_time(time);
        }
        for usage in &later.usage {
            self.add_usage(usage);
        }
    }
}

/// Adds `value` to the end of `list`, unless `list` holds it already.
fn list_once(list: &mut Vec<String>, value: &str) {
    if !list.iter().any(|seen| seen == value) {
        list.push(value.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::model::{ContextKind, TokenCounts};
    use crate::test_support::{TEST, at, text_at};

    fn usage(model: &str, input: u64, output: u64) -> Usage {
        Usage {
            model: Some(model.into()),
            tokens: TokenCounts {
                input,
                output,
                ..TokenCounts::default()
            },
        }
    }

    #[test]
    fn a_source_read_back_equals_the_one_declared() {
        let read_back: Source = serde_json::from_str("\"test\"").unwrap();
        assert_eq!(read_back, TEST);
        assert_eq!(Source::from("test".to_owned()), TEST);
        assert_eq!(TEST.id(), "test");
        assert_eq!(serde_json::to_string(&TEST).unwrap(), "\"test\"");
        let set: HashSet<Source> = [TEST, read_back].into_iter().collect();
        assert_eq!(set.len(), 1);
    }

    #[test]
    fn folders_keep_the_starting_folder_first_and_each_once() {
        let mut session = Session::new(TEST, "s1", SessionKind::Mine);
        session.see_folder("/work/app");
        session.see_folder("/work/app/web");
        session.see_folder("/work/app");
        assert_eq!(session.folder.as_deref(), Some("/work/app"));
        assert_eq!(session.folders, ["/work/app", "/work/app/web"]);
    }

    #[test]
    fn noting_messages_records_times_usage_models_and_the_first_typed_prompt() {
        let mut reminder = text_at("10:00:00", Author::Context, "<system-reminder>");
        reminder.context = Some(ContextKind::SystemReminder);
        let mut reply = text_at("10:02:00", Author::Agent, "On it.");
        reply.usage = Some(usage("model-a", 100, 20));
        let mut second_reply = text_at("10:01:00", Author::Agent, "Done.");
        second_reply.usage = Some(usage("model-a", 50, 10));
        let mut other_model = text_at("10:03:00", Author::Agent, "Checked.");
        other_model.usage = Some(usage("model-b", 7, 3));
        let messages = [
            reminder,
            text_at("10:00:30", Author::Person, "  \n"),
            text_at("10:00:40", Author::Person, "fix the login loop"),
            reply,
            second_reply,
            text_at("10:04:00", Author::Person, "and the tests"),
            other_model,
        ];

        let mut session = Session::new(TEST, "s1", SessionKind::Mine);
        session.note_messages(&messages);

        assert_eq!(
            session.titles.first_prompt.as_deref(),
            Some("fix the login loop")
        );
        assert_eq!(session.title().as_deref(), Some("fix the login loop"));
        assert_eq!(session.started, Some(at("10:00:00")));
        assert_eq!(session.last_active, Some(at("10:04:00")));
        assert_eq!(session.models, ["model-a", "model-b"]);
        assert_eq!(
            session.usage,
            [usage("model-a", 150, 30), usage("model-b", 7, 3)]
        );
    }

    #[test]
    fn a_later_read_merges_into_the_session() {
        let mut first = Session::new(TEST, "s1", SessionKind::Mine);
        first.titles.generated = Some("Fix login".into());
        first.titles.first_prompt = Some("fix the login loop".into());
        first.see_folder("/work/app");
        first.branch = Some("main".into());
        first.see_time(at("10:00:00"));
        first.see_time(at("10:05:00"));
        first.add_usage(&usage("model-a", 100, 20));
        first.see_cli_version("2.1.284");

        let mut later = Session::new(TEST, "s1", SessionKind::Mine);
        later.titles.custom = Some("Login loop".into());
        later.titles.first_prompt = Some("and the tests".into());
        later.see_folder("/work/app/web");
        later.branch = Some("fix/login".into());
        later.see_time(at("10:10:00"));
        later.add_usage(&usage("model-a", 5, 1));
        later.add_usage(&usage("model-b", 7, 3));
        later.see_cli_version("2.1.284");
        later.see_cli_version("2.1.332");
        later.see_cli_version("");

        first.merge(later);

        assert_eq!(first.title().as_deref(), Some("Login loop"));
        assert_eq!(first.titles.generated.as_deref(), Some("Fix login"));
        assert_eq!(
            first.titles.first_prompt.as_deref(),
            Some("fix the login loop")
        );
        assert_eq!(first.folder.as_deref(), Some("/work/app"));
        assert_eq!(first.folders, ["/work/app", "/work/app/web"]);
        assert_eq!(
            first.branch.as_deref(),
            Some("main"),
            "the branch it started on"
        );
        assert_eq!(first.models, ["model-a", "model-b"]);
        assert_eq!(first.cli_versions, ["2.1.284", "2.1.332"], "each once");
        assert_eq!(first.started, Some(at("10:00:00")));
        assert_eq!(first.last_active, Some(at("10:10:00")));
        assert_eq!(
            first.usage,
            [usage("model-a", 105, 21), usage("model-b", 7, 3)]
        );
    }

    #[test]
    fn a_read_that_saw_no_branch_or_link_keeps_the_ones_known() {
        let link = SubagentLink {
            parent_id: "parent".into(),
            spawned_by: Some("call-1".into()),
            agent_type: None,
            description: None,
            task: None,
        };
        let mut first = Session::new(TEST, "child", SessionKind::Subagent);
        first.subagent = Some(link.clone());
        first.branch = Some("main".into());
        first.merge(Session::new(TEST, "child", SessionKind::Subagent));
        assert_eq!(first.subagent, Some(link));
        assert_eq!(first.branch.as_deref(), Some("main"));
    }

    #[test]
    fn a_subagent_session_serialises_with_its_parent_and_spawning_call() {
        let mut session = Session::new(TEST, "child", SessionKind::Subagent);
        session.subagent = Some(SubagentLink {
            parent_id: "parent".into(),
            spawned_by: Some("call-1".into()),
            agent_type: Some("Explore".into()),
            description: Some("Find the config".into()),
            task: None,
        });
        session.see_folder("/work/app");
        session.branch = Some("main".into());
        session.see_time(at("10:00:00"));
        session.see_time(at("10:05:00"));
        session.add_usage(&usage("model-a", 10, 5));
        session.see_cli_version("2.1.332");

        let json = serde_json::to_value(&session).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "source": "test",
                "id": "child",
                "kind": "subagent",
                "subagent": {
                    "parentId": "parent",
                    "spawnedBy": "call-1",
                    "agentType": "Explore",
                    "description": "Find the config",
                    "task": null
                },
                "titles": { "custom": null, "generated": null, "firstPrompt": null },
                "folder": "/work/app",
                "folders": ["/work/app"],
                "branch": "main",
                "remote": null,
                "models": ["model-a"],
                "cliVersions": ["2.1.332"],
                "started": "2026-11-29T10:00:00Z",
                "lastActive": "2026-11-29T10:05:00Z",
                "usage": [{
                    "model": "model-a",
                    "tokens": { "input": 10, "cacheRead": 0, "cacheWrite": 0, "output": 5, "reasoning": 0 }
                }]
            })
        );
        assert_eq!(serde_json::from_value::<Session>(json).unwrap(), session);
    }
}
