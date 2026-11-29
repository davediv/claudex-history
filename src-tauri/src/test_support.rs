//! Builders the unit tests share.

use crate::model::{Author, Message, MessageKind, Source, Timestamp, ToolOutput, ToolStatus};

/// The source test sessions come from.
pub const TEST: Source = Source::new("test");

/// `time` (`HH:MM:SS`) on 2026-11-29, UTC.
pub fn at(time: &str) -> Timestamp {
    format!("2026-11-29T{time}Z").parse().unwrap()
}

/// A text message from `author`, with no time.
pub fn text(author: Author, text: &str) -> Message {
    Message::new(
        None,
        author,
        MessageKind::Text {
            text: text.into(),
            images: Vec::new(),
        },
    )
}

/// A text message from `author`, recorded at `time` (`HH:MM:SS`).
pub fn text_at(time: &str, author: Author, body: &str) -> Message {
    Message {
        time: Some(at(time)),
        ..text(author, body)
    }
}

/// A tool's output, with no images.
pub fn output(status: ToolStatus, text: &str) -> ToolOutput {
    ToolOutput {
        status,
        text: text.into(),
        images: Vec::new(),
    }
}

/// A mock app built from this app's real configuration and identifier.
pub fn mock_app() -> tauri::App<tauri::test::MockRuntime> {
    tauri::test::mock_builder()
        .build(tauri::generate_context!(test = true))
        .expect("mock app")
}
