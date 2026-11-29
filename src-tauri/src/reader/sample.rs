//! A reader that reads nothing: the smallest complete [`Reader`], kept as the
//! template for adding a source (D-30). It declares its own [`Source`] and
//! needs no change anywhere else.

use std::path::Path;

use super::{ReadError, Reader, SessionFile, Translation};
use crate::model::{Session, SessionKind, Source};

/// The sample reader's source.
pub const SOURCE: Source = Source::new("sample");

/// A reader that recognises no folder, lists no session and reads no message.
#[derive(Debug, Clone, Copy, Default)]
pub struct SampleReader;

impl Reader for SampleReader {
    fn source(&self) -> Source {
        SOURCE
    }

    fn name(&self) -> &str {
        "Sample"
    }

    fn recognises(&self, _folder: &Path) -> Result<bool, ReadError> {
        Ok(false)
    }

    fn list(&self, _folder: &Path) -> Result<Vec<SessionFile>, ReadError> {
        Ok(Vec::new())
    }

    fn translate(&self, file: &SessionFile, offset: u64) -> Result<Translation, ReadError> {
        Ok(Translation {
            session: Session::new(SOURCE, file.id.clone(), SessionKind::Mine),
            messages: Vec::new(),
            offset,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::{Position, ReadReport, read};

    fn is_send_and_sync<T: Send + Sync + ?Sized>() {}

    #[test]
    fn a_third_source_reads_through_the_interface_into_the_model() {
        is_send_and_sync::<dyn Reader>();
        let readers: Vec<Box<dyn Reader>> = vec![Box::new(SampleReader)];
        let reader = readers[0].as_ref();
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));

        assert_eq!(reader.source(), SOURCE);
        assert_eq!(reader.source().id(), "sample");
        assert_eq!(reader.name(), "Sample");
        assert!(!reader.recognises(folder).unwrap());
        assert!(reader.list(folder).unwrap().is_empty());

        let file = SessionFile {
            source: SOURCE,
            id: "s1".into(),
            path: folder.join("s1.sample"),
            size: 64,
            modified: crate::test_support::at("10:00:00"),
            compressed: false,
        };
        let from = Position {
            offset: 64,
            next_order: 7,
        };
        let result = read(reader, &file, from).unwrap();

        assert!(result.messages.is_empty());
        assert_eq!(result.position, from);
        assert_eq!(result.report, ReadReport::default());
        assert_eq!(
            result.session,
            Session::new(SOURCE, "s1", SessionKind::Mine)
        );
        assert_eq!(result.session.title(), None);
    }
}
