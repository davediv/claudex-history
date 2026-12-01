//! The common shape every source is read into.
//!
//! Each reader translates its source's files into these types, and the index,
//! search, stats and interface build on them alone, so nothing about a
//! source's file format leaks past its reader (D-30, D-92). The types cross
//! the bridge to the interface as JSON: structs in camelCase, enums with data
//! tagged by an explicit field, and fieldless enums as camelCase strings.

mod message;
mod prices;
mod session;
mod title;
mod tool;
mod usage;

pub use message::{
    Author, ContextKind, Image, Marker, MarkerKind, Message, MessageKind, Unrecognised,
    UnrecognisedReason, pair_tool_results,
};
pub use prices::{PriceEntry, PriceTable};
pub use session::{Session, SessionKind, Source, SubagentLink};
pub use title::{TITLE_MAX_CHARS, TitleCandidates, non_blank_line, one_line};
pub use tool::{
    DiffHunk, DiffLine, FileChange, FileEdit, TARGET_MAX_CHARS, ToolCall, ToolName, ToolOutput,
    ToolResult, ToolStatus,
};
pub use usage::{TokenCounts, Usage};

/// A point in time. Every time in the model is UTC and crosses the bridge as
/// an RFC 3339 string; a file's modified time converts with
/// `Timestamp::from(system_time)`.
pub type Timestamp = chrono::DateTime<chrono::Utc>;

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::Timestamp;

    #[test]
    fn a_file_time_and_a_recorded_time_share_one_representation() {
        let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_796_119_200);
        let recorded: Timestamp = "2026-12-01T10:00:00Z".parse().unwrap();
        assert_eq!(Timestamp::from(modified), recorded);
        assert_eq!(
            serde_json::to_value(recorded).unwrap(),
            "2026-12-01T10:00:00Z"
        );
    }
}
