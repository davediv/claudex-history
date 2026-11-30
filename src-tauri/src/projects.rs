//! Projects: sessions grouped by the git repository they worked in (US-25,
//! D-32, D-95, D-107).
//!
//! A session belongs to the project of the folder it started in. That
//! folder's repository is found by walking up from it to the nearest folder
//! holding `.git`; a linked worktree resolves to its main repository, so
//! subfolders and worktrees of one repository form one project, shared by
//! both sources. A folder outside git is a project of its own. When the
//! folder is gone, the remote Codex recorded joins the session to a known
//! project with that remote; otherwise the recorded path stands in.
//!
//! Finding a repository only reads its metadata (`.git`, `commondir` and
//! `config`): it never runs git and never writes there (NFR-01).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::db::{DbError, Index, UnplacedSession};

/// A git repository, as a project knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Repository {
    /// Its main working folder, canonical.
    root: PathBuf,
    /// The address of its remote: `origin`, else the first one configured.
    remote: Option<String>,
}

/// The repository `folder` is in, if any: the nearest folder at or above it
/// that holds `.git`, with a linked worktree resolved to its main repository.
fn find_repository(folder: &Path) -> Option<Repository> {
    folder.ancestors().find_map(repository_at)
}

/// The repository whose working folder is `dir`, if it is one.
fn repository_at(dir: &Path) -> Option<Repository> {
    let dot_git = dir.join(".git");
    let (root, common) = if fs::metadata(&dot_git).ok()?.is_dir() {
        (dir.to_owned(), dot_git)
    } else {
        // A linked worktree or a submodule: `.git` is a file naming the
        // folder git keeps this working folder's files in.
        let named = fs::read_to_string(&dot_git).ok()?;
        let git_dir = dir.join(named.strip_prefix("gitdir:")?.trim());
        match fs::read_to_string(git_dir.join("commondir")) {
            // A worktree shares its main repository's files: the main
            // working folder is the one holding them as `.git`.
            Ok(common) => {
                let common = canonical(&git_dir.join(common.trim()));
                let root = match common.file_name() {
                    Some(name) if name == ".git" => common.parent()?.to_owned(),
                    // A bare repository has no working folder of its own.
                    _ => common.clone(),
                };
                (root, common)
            }
            Err(_) => (dir.to_owned(), git_dir),
        }
    };
    Some(Repository {
        root: canonical(&root),
        remote: remote_in(&common.join("config")),
    })
}

/// The `origin` remote's address in the git config at `config`, else the
/// first remote's.
fn remote_in(config: &Path) -> Option<String> {
    let text = fs::read_to_string(config).ok()?;
    let mut section = "";
    let mut first = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
            continue;
        }
        if !section.starts_with("[remote ") {
            continue;
        }
        if let Some((key, value)) = line.split_once('=')
            && key.trim() == "url"
        {
            let url = value.trim().to_owned();
            if section == "[remote \"origin\"]" {
                return Some(url);
            }
            first.get_or_insert(url);
        }
    }
    first
}

/// `url` reduced to the host and path it names, so the forms git accepts for
/// one remote compare equal: `https://example.com/you/app.git`,
/// `git@example.com:you/app` and `ssh://git@example.com:22/you/app/`.
fn remote_key(url: &str) -> String {
    let url = url.trim();
    let address = match url.split_once("://") {
        Some((_, rest)) => rest.to_owned(),
        // The scp-like form, `host:path`.
        None => match url.split_once(':') {
            Some((host, path)) if !host.contains('/') => format!("{host}/{path}"),
            _ => url.to_owned(),
        },
    };
    let (authority, path) = address.split_once('/').unwrap_or((&address, ""));
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = host.split(':').next().unwrap_or(host);
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    format!(
        "{}/{}",
        host.to_ascii_lowercase(),
        path.trim_end_matches('/')
    )
}

/// `path` with every link resolved, or as given when it cannot be: on macOS
/// `/tmp` is a link to `/private/tmp`, and git records the resolved form.
fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}

/// The last part of a path, its name.
fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// The root of the project `folder` puts its sessions in: its repository's
/// main working folder, a worktree's and a subfolder's included, or the
/// folder itself outside git; `None` when the folder is not there.
pub fn project_root(folder: &Path) -> Option<PathBuf> {
    if !folder.is_dir() {
        return None;
    }
    Some(match find_repository(folder) {
        Some(repository) => repository.root,
        None => canonical(folder),
    })
}

/// A project kept out of the app, as runs recognise its sessions (D-51).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exclusion {
    /// Its root.
    pub root: PathBuf,
    /// Its repository's remote, if it has one.
    pub remote: Option<String>,
}

/// Whether a session started in `folder`, whose source recorded `remote`,
/// belongs to an excluded project: its project's root is excluded, or, with
/// the folder gone, its recorded path is inside an excluded root or its
/// remote is an excluded project's, as it would have joined that project
/// (D-51, D-95).
pub fn is_excluded(folder: &str, remote: Option<&str>, exclusions: &[Exclusion]) -> bool {
    if exclusions.is_empty() {
        return false;
    }
    let path = Path::new(folder);
    if let Some(root) = project_root(path) {
        return exclusions.iter().any(|exclusion| exclusion.root == root);
    }
    let remote = remote.map(remote_key);
    exclusions.iter().any(|exclusion| {
        path.starts_with(&exclusion.root)
            || remote.is_some() && exclusion.remote.as_deref().map(remote_key) == remote
    })
}

/// Puts sessions into projects, remembering where each folder led for as
/// long as it lives, such as one indexing run: the folder's project, or
/// `None` when the folder is gone.
#[derive(Default)]
pub struct Resolver {
    places: HashMap<String, Option<i64>>,
}

impl Resolver {
    /// Puts the session at `row`, if it is in no project yet and its folder
    /// is there, into the project of its repository or of the folder itself.
    /// One whose folder is gone waits for [`Resolver::place_all`].
    pub fn place(&mut self, index: &Index, row: i64) -> Result<(), DbError> {
        if let Some(session) = index.unplaced_session(row)? {
            self.place_present(index, &session)?;
        }
        Ok(())
    }

    /// Puts every session not yet in a project into one. Those whose folder
    /// is there go first, so a session whose folder is gone can join by
    /// remote a project they made known (D-95).
    pub fn place_all(&mut self, index: &Index) -> Result<(), DbError> {
        let mut gone = Vec::new();
        for session in index.unplaced_sessions()? {
            if !self.place_present(index, &session)? {
                gone.push(session);
            }
        }
        if gone.is_empty() {
            return Ok(());
        }
        let known: Vec<(i64, String)> = index
            .project_remotes()?
            .into_iter()
            .map(|(project, remote)| (project, remote_key(&remote)))
            .collect();
        for UnplacedSession {
            row_id,
            folder,
            remote,
        } in gone
        {
            let joined = remote.as_deref().map(remote_key).and_then(|key| {
                known
                    .iter()
                    .find(|(_, known)| *known == key)
                    .map(|(project, _)| *project)
            });
            let project = match joined {
                Some(project) => project,
                None => index.upsert_project(&folder, &folder, None)?,
            };
            index.set_session_project(row_id, Some(project))?;
        }
        Ok(())
    }

    /// Puts `session` into its folder's project when the folder is there;
    /// whether it did.
    fn place_present(&mut self, index: &Index, session: &UnplacedSession) -> Result<bool, DbError> {
        let Some(project) = self.project_of(index, &session.folder)? else {
            return Ok(false);
        };
        index.set_session_project(session.row_id, Some(project))?;
        Ok(true)
    }

    /// The project `folder` puts its sessions in, found once per folder;
    /// `None` when the folder is gone.
    fn project_of(&mut self, index: &Index, folder: &str) -> Result<Option<i64>, DbError> {
        if let Some(place) = self.places.get(folder) {
            return Ok(*place);
        }
        let path = Path::new(folder);
        let place = if !path.is_dir() {
            None
        } else {
            let (root, remote) = match find_repository(path) {
                Some(repository) => (repository.root, repository.remote),
                None => (canonical(path), None),
            };
            Some(index.upsert_project(
                &root.to_string_lossy(),
                &name_of(&root),
                remote.as_deref(),
            )?)
        };
        self.places.insert(folder.to_owned(), place);
        Ok(place)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{SessionFilter, SessionState};
    use crate::model::{Session, SessionKind};
    use crate::test_support::{
        TEST, at, expected_sessions, fixture_repos, indexed_corpus, snapshot, temp_index,
    };

    #[test]
    fn a_session_folder_is_in_an_excluded_project_by_subfolder_worktree_or_recorded_path() {
        let root = fixture_repos();
        let quartz = canonical(&root.join("quartz-app"));
        let remote = "https://example.com/fixtures/quartz-app.git";
        let excluded = [Exclusion {
            root: quartz.clone(),
            remote: Some(remote.into()),
        }];
        for folder in [
            "quartz-app",
            "quartz-app/packages/api",
            "quartz-app-feature",
        ] {
            let folder = root.join(folder);
            assert!(
                is_excluded(&folder.to_string_lossy(), None, &excluded),
                "{folder:?}"
            );
        }
        let harbor = root.join("harbor-cli");
        assert!(!is_excluded(
            &harbor.to_string_lossy(),
            Some(remote),
            &excluded
        ));
        // A folder that is gone is placed by its recorded path, or by the
        // remote that would have joined it to the project (D-95).
        let gone = quartz.join("deleted/subfolder");
        assert!(is_excluded(&gone.to_string_lossy(), None, &excluded));
        assert!(!is_excluded("/elsewhere/quartz-app-copy", None, &excluded));
        assert!(is_excluded(
            "/elsewhere/quartz-app-copy",
            Some("git@example.com:fixtures/quartz-app"),
            &excluded
        ));
        assert!(!is_excluded(&quartz.to_string_lossy(), None, &[]));
    }

    #[test]
    fn project_remotes_compare_by_host_and_path() {
        let key = remote_key("https://example.com/fixtures/quartz-app.git");
        assert_eq!(key, "example.com/fixtures/quartz-app");
        for same in [
            "git@example.com:fixtures/quartz-app.git",
            "ssh://git@EXAMPLE.com:22/fixtures/quartz-app/",
            "https://user@example.com/fixtures/quartz-app",
        ] {
            assert_eq!(remote_key(same), key, "{same}");
        }
        assert_ne!(remote_key("https://example.com/fixtures/harbor-cli"), key);
    }

    #[test]
    fn a_project_repository_is_found_from_its_root_a_subfolder_and_a_worktree() {
        let root = fixture_repos();
        let quartz = canonical(&root.join("quartz-app"));
        for folder in [
            "quartz-app",
            "quartz-app/packages/api",
            "quartz-app-feature",
        ] {
            let repository = find_repository(&root.join(folder)).unwrap();
            assert_eq!(repository.root, quartz, "{folder}");
            assert_eq!(
                repository.remote.as_deref(),
                Some("https://example.com/fixtures/quartz-app.git")
            );
        }
        assert_eq!(find_repository(&root.join("scratch-notes")), None);
    }

    #[test]
    fn project_resolution_groups_the_fixture_corpus_by_repository() {
        let root = fixture_repos();
        let before = snapshot(&root);
        let (_corpus, _data, index) = indexed_corpus();
        assert_eq!(snapshot(&root), before, "resolution changed a repository");

        let list = index.project_list(SessionFilter::Everything).unwrap();
        let name_of_project = |source: &str, id: &str| {
            let stored = index
                .session(&crate::model::Source::from(source.to_owned()), id)
                .unwrap()
                .unwrap();
            let project = stored.project_id.expect("every session is placed");
            list.projects
                .iter()
                .find(|summary| summary.id == project)
                .map(|summary| summary.name.clone())
                .unwrap()
        };
        for figure in expected_sessions(None) {
            if figure["kind"] == "subagent" {
                continue;
            }
            let name = name_of_project(
                figure["source"].as_str().unwrap(),
                figure["id"].as_str().unwrap(),
            );
            assert_eq!(
                name,
                figure["project"].as_str().unwrap(),
                "{}",
                figure["key"]
            );
        }

        let quartz = list
            .projects
            .iter()
            .find(|project| project.name == "quartz-app")
            .unwrap();
        assert_eq!(
            quartz.remote.as_deref(),
            Some("https://example.com/fixtures/quartz-app.git")
        );
        assert_eq!(Path::new(&quartz.root), canonical(&root.join("quartz-app")));
        let gone = list
            .projects
            .iter()
            .find(|project| project.root == "/tmp/claudex-fixtures/gone-project")
            .unwrap();
        assert_eq!(gone.name, "/tmp/claudex-fixtures/gone-project");
    }

    #[test]
    fn a_session_belongs_to_the_project_of_the_folder_it_started_in() {
        let root = fixture_repos();
        let (_dir, index) = temp_index();
        let mut session = Session::new(TEST, "moved", SessionKind::Mine);
        session.see_folder(&root.join("harbor-cli").to_string_lossy());
        session.see_folder(&root.join("scratch-notes").to_string_lossy());
        session.see_time(at("10:00:00"));
        let row = index
            .upsert_session(&session, SessionState::SourcePresent)
            .unwrap();
        Resolver::default().place_all(&index).unwrap();
        let list = index.project_list(SessionFilter::Mine).unwrap();
        assert_eq!(list.projects.len(), 1);
        assert_eq!(list.projects[0].name, "harbor-cli");
        assert_eq!(
            index.session(&TEST, "moved").unwrap().unwrap().project_id,
            Some(list.projects[0].id)
        );
        assert!(row > 0);
    }

    #[test]
    fn a_session_whose_folder_is_gone_joins_by_remote_or_stands_in_by_path() {
        let root = fixture_repos();
        let (_dir, index) = temp_index();
        let mut present = Session::new(TEST, "present", SessionKind::Mine);
        present.see_folder(&root.join("quartz-app").to_string_lossy());
        let mut clone = Session::new(TEST, "clone", SessionKind::Mine);
        clone.see_folder("/tmp/claudex-fixtures/no-such-clone");
        clone.remote = Some("git@example.com:fixtures/quartz-app.git".into());
        let mut lost = Session::new(TEST, "lost", SessionKind::Headless);
        lost.see_folder("/tmp/claudex-fixtures/no-such-folder");
        lost.remote = Some("https://example.com/fixtures/unknown.git".into());
        // The gone sessions are indexed first: the order must not matter.
        for session in [&clone, &lost, &present] {
            index
                .upsert_session(session, SessionState::SourcePresent)
                .unwrap();
        }
        Resolver::default().place_all(&index).unwrap();
        let project = |id: &str| index.session(&TEST, id).unwrap().unwrap().project_id;
        assert_eq!(project("clone"), project("present"));
        let list = index.project_list(SessionFilter::Everything).unwrap();
        let lost = list
            .projects
            .iter()
            .find(|summary| Some(summary.id) == project("lost"))
            .unwrap();
        assert_eq!(lost.name, "/tmp/claudex-fixtures/no-such-folder");
        assert_eq!(lost.root, "/tmp/claudex-fixtures/no-such-folder");
    }
}
