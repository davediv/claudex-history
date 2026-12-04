//! The performance benchmark (TEST-P3-001): NFR-02 to NFR-06 measured, and
//! the tokenizer question settled (D-99, D-100). It is not part of any
//! default test run:
//!
//! - `bun run bench` generates a synthetic library (5 GB unless
//!   `CLAUDEX_BENCH_GB` says otherwise), indexes half of it as a first index,
//!   then the rest, and measures the 5 GB library.
//! - `bun run bench:real` measures the person's own stores, read-only, into a
//!   temporary data folder, and prints numbers only.
//!
//! The work goes in `CLAUDEX_BENCH_DIR` (the system's temporary folder
//! unless set) and is deleted at the end, unless `CLAUDEX_BENCH_KEEP=1` keeps
//! it. `CLAUDEX_BENCH_SEARCH=<data folder>` measures search alone on an
//! index kept that way. `CLAUDEX_BENCH_IDLE_SECS` sets how long idle CPU is
//! measured (30 s).

mod gate;
mod library;
pub(crate) mod recall;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use tauri::Manager;

use crate::db::{ChipFilters, Index, SearchOrder, SearchQuery, SessionFilter};
use crate::indexer::stores::{self, Environment, Store};
use crate::indexer::watch::{self, WatchConfig};
use crate::indexer::{IndexStatus, Indexing};
use crate::model::Source;
use crate::reader::claude::SOURCE as CLAUDE_CODE;
use crate::test_support::{mock_app, stores_at};
use library::{Generated, LARGE_SESSION, MB};

/// The targets (NFR-02 to NFR-06, D-99).
const SEARCH_P95_MS: f64 = 100.0;
const FIRST_CONTENT_MS: f64 = 500.0;
const FIRST_INDEX_S: f64 = 300.0;
const IDLE_CPU_PERCENT: f64 = 1.0;
/// A gigabyte, in bytes.
const GB: f64 = 1024.0 * MB;

/// One query of the fixed set.
struct Query {
    text: &'static str,
    filter: SessionFilter,
    order: SearchOrder,
    /// A `source:` chip.
    source: Option<&'static str>,
    tools: bool,
}

const fn query(text: &'static str) -> Query {
    Query {
        text,
        filter: SessionFilter::Mine,
        order: SearchOrder::Relevance,
        source: None,
        tools: false,
    }
}

/// The fixed query set: common and rarer words, phrases, every keystroke of
/// a query as it is typed, other orders and filters, a chip, and tools and
/// thinking switched on.
const QUERIES: &[Query] = &[
    query("the"),
    query("error"),
    query("build cache"),
    query("\"return value\""),
    query("transcript"),
    query("subagent archive"),
    query("sqlite migration"),
    query("redirect loop"),
    query("r"),
    query("ra"),
    query("ran"),
    query("rank"),
    query("ranki"),
    query("rankin"),
    query("ranking"),
    query("ranking o"),
    query("ranking or"),
    query("ranking ord"),
    query("ranking order"),
    query("p"),
    query("pa"),
    query("par"),
    query("pars"),
    query("parse"),
    Query {
        order: SearchOrder::Newest,
        ..query("index")
    },
    Query {
        filter: SessionFilter::Everything,
        ..query("timeout retry")
    },
    Query {
        source: Some("codex"),
        ..query("test")
    },
    Query {
        tools: true,
        ..query("error")
    },
    Query {
        tools: true,
        filter: SessionFilter::Everything,
        ..query("cargo")
    },
];

/// How many times each query is measured, after one warming round.
const ROUNDS: usize = 3;

/// The benchmark's settings, from the environment.
struct Settings {
    real: bool,
    bytes: u64,
    dir: PathBuf,
    idle: Duration,
    /// Whether the work folder is kept at the end.
    keep: bool,
    /// The data folder of a kept index, to measure search alone.
    search: Option<PathBuf>,
}

/// The environment variable `name`, when it is set and not empty.
fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// Whether the environment variable `name` is set to something other
/// than `0`.
fn flag(name: &str) -> bool {
    var(name).is_some_and(|value| value != "0")
}

impl Settings {
    fn from_env() -> Self {
        let gigabytes: f64 = var("CLAUDEX_BENCH_GB")
            .and_then(|value| value.parse().ok())
            .unwrap_or(5.0);
        Self {
            real: flag("CLAUDEX_BENCH_REAL"),
            bytes: (gigabytes * GB) as u64,
            dir: var("CLAUDEX_BENCH_DIR").map_or_else(std::env::temp_dir, PathBuf::from),
            idle: Duration::from_secs(
                var("CLAUDEX_BENCH_IDLE_SECS")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(30),
            ),
            keep: flag("CLAUDEX_BENCH_KEEP"),
            search: var("CLAUDEX_BENCH_SEARCH").map(PathBuf::from),
        }
    }
}

#[test]
#[ignore = "the performance benchmark; run by `bun run bench` or `bun run bench:real`"]
fn benchmark() {
    let settings = Settings::from_env();
    if let Some(data) = &settings.search {
        println!(
            "Claudex History benchmark: search alone, on {}",
            data.display()
        );
        report_search(&Index::open_in(data).expect("open the index"));
        return;
    }
    let work = settings
        .dir
        .join(format!("claudex-bench-{}", std::process::id()));
    std::fs::create_dir_all(&work).expect("create the work folder");
    let data = work.join("data");
    std::fs::create_dir_all(&data).expect("create the data folder");
    if settings.real {
        real(&settings, &data);
    } else {
        synthetic(&settings, &work.join("library"), &data);
    }
    if settings.keep {
        println!("  kept: {}", work.display());
    } else {
        let _ = std::fs::remove_dir_all(&work);
    }
}

/// Measures a synthetic library of `settings.bytes`.
fn synthetic(settings: &Settings, library: &Path, data: &Path) {
    let (claude, codex) = (library.join("claude"), library.join("codex"));
    let find = {
        let (claude, codex) = (claude.clone(), codex.clone());
        move || stores_at(&claude, &codex)
    };
    println!(
        "Claudex History benchmark: a synthetic library of {}",
        gb(settings.bytes)
    );

    let half = settings.bytes / 2;
    let started = Instant::now();
    let mut made = library::generate(library, half, 1, true);
    println!(
        "  generated {} in {:.0} s",
        gb(made.bytes_read),
        started.elapsed().as_secs_f64()
    );
    let first = index_watched(data, find.clone(), true, None);
    report_first_index(&first, made.bytes_read);

    let started = Instant::now();
    let rest = library::generate(library, settings.bytes - made.bytes_read, 2, false);
    made.add(&rest);
    println!(
        "  generated {} more in {:.0} s",
        gb(rest.bytes_read),
        started.elapsed().as_secs_f64()
    );
    let second = index_watched(data, find, false, Some(settings.idle));
    println!(
        "  indexing the next {} took {:.1} s",
        gb(rest.bytes_read),
        second.took.as_secs_f64()
    );
    describe_library(&made);

    measure_library(
        data,
        &CLAUDE_CODE,
        LARGE_SESSION,
        made.bytes_on_disk,
        second.idle_cpu,
    );
}

/// Measures the person's own stores, read-only, printing numbers only.
fn real(settings: &Settings, data: &Path) {
    println!("Claudex History benchmark: this Mac's stores, read-only");
    let stores = stores::locate(&Environment::current());
    let before = snapshot(&stores);
    let on_disk: u64 = before.values().map(|(size, _)| size).sum();
    println!("  {} session files, {} on disk", before.len(), gb(on_disk));
    let first = index_watched(
        data,
        || stores::locate(&Environment::current()),
        true,
        Some(settings.idle),
    );
    report_first_index(&first, on_disk);

    let index = Index::open_in(data).expect("open the index");
    let (source, id, size): (String, String, i64) = index
        .conn_for_tests()
        .query_row(
            "SELECT source, session_id, coalesce(file_size, 0) FROM sessions
             WHERE kind <> 'subagent' ORDER BY file_size DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("the largest session");
    drop(index);
    println!("  the largest session's file: {:.1} MB", size as f64 / MB);
    let source = match source.as_str() {
        "codex" => crate::reader::codex::SOURCE,
        _ => CLAUDE_CODE,
    };
    measure_library(data, &source, &id, on_disk, first.idle_cpu);

    let after = snapshot(&stores::locate(&Environment::current()));
    let changed = compare_snapshots(&before, &after);
    println!(
        "  the stores: {} files gone, {} shorter, {} rewritten, {} grown, {} new while it ran",
        changed.gone, changed.shrunk, changed.rewritten, changed.grown, changed.new
    );
    assert_eq!(
        (changed.gone, changed.shrunk, changed.rewritten),
        (0, 0, 0),
        "the benchmark only reads the stores; a file grown or new is a session still being written"
    );
}

/// A first index through the indexing service, as the app runs it.
struct Indexed {
    took: Duration,
    /// Search latencies sampled while it ran, in milliseconds.
    during: Vec<f64>,
    /// The process's CPU use while idle afterwards, in percent of one core,
    /// when it was measured.
    idle_cpu: Option<f64>,
    /// The most memory the process held, in bytes.
    peak_memory: u64,
}

/// Starts the indexing service on `data` over the stores `find` finds and
/// times it until its run settles, searching every 250 ms meanwhile when
/// `sample`, to tell whether the app stays usable (NFR-05); with `idle`, then
/// measures the CPU it uses for that long with nothing to do.
fn index_watched(
    data: &Path,
    find: impl Fn() -> Vec<Store> + Send + Clone + 'static,
    sample: bool,
    idle: Option<Duration>,
) -> Indexed {
    let app = mock_app();
    app.manage(Indexing::default());
    let started = Instant::now();
    let service = watch::start(app.handle(), data.to_owned(), find, WatchConfig::default())
        .expect("start the indexing service");
    let status = || -> IndexStatus { app.state::<Indexing>().status() };
    // Settled once a run finished, or the service failed.
    let settled = |status: &IndexStatus| {
        status.problem.is_some() || (!status.running && status.last_run.is_some())
    };

    let done = Arc::new(AtomicBool::new(false));
    let during = thread::scope(|scope| {
        let sampler = {
            let done = done.clone();
            scope.spawn(move || {
                let mut latencies = Vec::new();
                while sample && !done.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(250));
                    let Ok(index) = Index::open_in(data) else {
                        continue;
                    };
                    let started = Instant::now();
                    if index.search(&search_query(&QUERIES[1])).is_ok() {
                        latencies.push(started.elapsed().as_secs_f64() * 1e3);
                    }
                }
                latencies
            })
        };
        while !settled(&status()) {
            thread::sleep(Duration::from_millis(100));
        }
        done.store(true, Ordering::SeqCst);
        sampler.join().expect("the search sampler")
    });
    let took = started.elapsed();
    if let Some(problem) = status().problem {
        panic!("indexing failed: {problem}");
    }

    let idle_cpu = idle.map(|idle| {
        thread::sleep(Duration::from_secs(2));
        let (cpu, wall) = (cpu_time(), Instant::now());
        thread::sleep(idle);
        (cpu_time() - cpu).as_secs_f64() / wall.elapsed().as_secs_f64() * 100.0
    });
    app.state::<Indexing>().stop();
    service.join().expect("the indexing service ends");
    Indexed {
        took,
        during,
        idle_cpu,
        peak_memory: peak_memory(),
    }
}

fn report_first_index(first: &Indexed, bytes: u64) {
    let seconds = first.took.as_secs_f64();
    let scaled = seconds * (2.5 * GB) / bytes as f64;
    println!(
        "  first index of {}: {seconds:.1} s, {:.0} MB/s, so 2.5 GB in about {scaled:.0} s (target {FIRST_INDEX_S:.0} s: {})",
        gb(bytes),
        bytes as f64 / MB / seconds,
        verdict(scaled <= FIRST_INDEX_S)
    );
    let during = Percentiles::of(&first.during);
    println!(
        "    search while it ran: p50 {:.1} ms, p95 {:.1} ms, max {:.1} ms over {} searches",
        during.p50,
        during.p95,
        during.max,
        first.during.len()
    );
    println!(
        "    the most memory held: {:.0} MB",
        first.peak_memory as f64 / MB
    );
}

fn describe_library(made: &Generated) {
    println!(
        "  the library: {} read ({} on disk), {} Claude Code sessions with {} subagent transcripts, {} Codex rollouts",
        gb(made.bytes_read),
        gb(made.bytes_on_disk),
        made.claude_sessions,
        made.subagents,
        made.codex_rollouts
    );
    println!(
        "    tool output {:.0}% of the bytes read, longest line {:.2} MB",
        made.tool_output as f64 / made.bytes_read as f64 * 100.0,
        made.longest_line as f64 / MB
    );
}

/// Measures search, a large transcript's first content, idle CPU, the
/// index's size against the library's `on_disk` bytes, and the tokenizer.
fn measure_library(data: &Path, source: &Source, large: &str, on_disk: u64, idle_cpu: Option<f64>) {
    report_search(&Index::open_in(data).expect("open the index"));

    let first_content = first_content(data, source, large);
    println!(
        "  a large transcript's first content: {first_content:.1} ms (target {FIRST_CONTENT_MS:.0} ms: {})",
        verdict(first_content <= FIRST_CONTENT_MS)
    );
    if let Some(cpu) = idle_cpu {
        println!(
            "  idle CPU of the core: {cpu:.2}% of one core (target {IDLE_CPU_PERCENT:.0}%: {})",
            verdict(cpu < IDLE_CPU_PERCENT)
        );
    }
    let index_bytes = crate::db::index_bytes(data);
    let archive_bytes: u64 = crate::archive::Archive::in_data_dir(data)
        .sizes()
        .map(|sizes| sizes.values().sum())
        .unwrap_or(0);
    println!(
        "  size: the index {} ({:.2}x the library on disk), the archive {} ({:.2}x)",
        gb(index_bytes),
        index_bytes as f64 / on_disk as f64,
        gb(archive_bytes),
        archive_bytes as f64 / on_disk as f64
    );
    let pieces = trigram_bytes(data);
    println!(
        "    of which the trigram index of what was said: about {}, {:.0}% more than the index without it",
        gb(pieces),
        100.0 * pieces as f64 / index_bytes.saturating_sub(pieces).max(1) as f64
    );
    tokenizer(data);
}

/// About how many bytes the trigram index of what was said holds (D-100):
/// its lists of rows, the sizes of its rows and its terms. It keeps no text.
fn trigram_bytes(data: &Path) -> u64 {
    let index = Index::open_in(data).expect("open the index");
    index
        .conn_for_tests()
        .query_row(
            "SELECT (SELECT coalesce(sum(length(block)), 0) FROM message_trigram_data)
                + (SELECT coalesce(sum(length(sz)), 0) FROM message_trigram_docsize)
                + (SELECT coalesce(sum(length(term)) + 16 * count(*), 0) FROM message_trigram_idx)",
            [],
            |row| row.get(0),
        )
        .expect("the trigram index's size")
}

/// Measures the fixed query set on `index` and prints the figures.
fn report_search(index: &Index) {
    let (latencies, slowest) = search_latencies(index);
    let search = Percentiles::of(&latencies);
    println!(
        "  search: p50 {:.1} ms, p95 {:.1} ms, max {:.1} ms over {} queries x {ROUNDS} (target p95 {SEARCH_P95_MS:.0} ms: {})",
        search.p50,
        search.p95,
        search.max,
        QUERIES.len(),
        verdict(search.p95 <= SEARCH_P95_MS)
    );
    let slow: Vec<String> = slowest
        .iter()
        .take(5)
        .map(|(at, ms)| format!("#{} {ms:.0} ms", at + 1))
        .collect();
    println!("    slowest queries: {}", slow.join(", "));
}

/// Every query's latency in milliseconds over [`ROUNDS`] after a warming
/// round, and the queries from slowest, by their worst time.
fn search_latencies(index: &Index) -> (Vec<f64>, Vec<(usize, f64)>) {
    for query in QUERIES {
        index.search(&search_query(query)).expect("search");
    }
    let mut latencies = Vec::new();
    let mut worst = vec![0.0_f64; QUERIES.len()];
    for _ in 0..ROUNDS {
        for (at, query) in QUERIES.iter().enumerate() {
            let started = Instant::now();
            index.search(&search_query(query)).expect("search");
            let ms = started.elapsed().as_secs_f64() * 1e3;
            latencies.push(ms);
            worst[at] = worst[at].max(ms);
        }
    }
    let mut slowest: Vec<(usize, f64)> = worst.into_iter().enumerate().collect();
    slowest.sort_by(|a, b| b.1.total_cmp(&a.1));
    (latencies, slowest)
}

fn search_query(query: &Query) -> SearchQuery {
    SearchQuery {
        text: query.text.into(),
        filter: query.filter,
        order: query.order,
        chips: ChipFilters {
            sources: query
                .source
                .map(|source| vec![source.to_owned()])
                .unwrap_or_default(),
            ..ChipFilters::default()
        },
        include_tools: query.tools,
    }
}

/// How long the session `id` takes to show its first content, as opening it
/// asks the core: its header, then its first page of 50 messages, through a
/// connection of its own.
fn first_content(data: &Path, source: &Source, id: &str) -> f64 {
    let started = Instant::now();
    let index = Index::open_in(data).expect("open the index");
    index
        .session_detail(source, id)
        .expect("its header")
        .expect("an indexed session");
    let page = index
        .transcript_page(source, id, false, 0, 50)
        .expect("its first page")
        .expect("an indexed session");
    assert!(!page.rows.is_empty(), "the transcript shows messages");
    started.elapsed().as_secs_f64() * 1e3
}

/// The recall of word-and-prefix matching against a trigram index, and what
/// a trigram index would cost, measured on a sample of the index's text.
fn tokenizer(data: &Path) {
    println!("  tokenizer: what each finds (word-and-prefix / trigram)");
    for (probe, found) in recall::PROBES.iter().zip(recall::compare()) {
        println!(
            "    {:<16} {:<44} {:<5} / {}",
            probe.query,
            probe.looks_for,
            yes(found.words),
            yes(found.trigram)
        );
    }

    let index = Index::open_in(data).expect("open the index");
    let conn = index.conn_for_tests();
    conn.execute_batch(
        "CREATE TEMP TABLE sample AS SELECT text FROM main.message_text LIMIT 200000;",
    )
    .expect("the sample");
    let sample_bytes: i64 = conn
        .query_row(
            "SELECT coalesce(sum(length(CAST(text AS BLOB))), 0) FROM temp.sample",
            [],
            |row| row.get(0),
        )
        .expect("the sample's size");
    // Each index in a database of its own, whose size is the index's.
    let build = |table: &str, tokenize: &str| -> f64 {
        let file = data.join(format!("sample-{table}.db"));
        conn.execute(
            "ATTACH DATABASE ?1 AS ?2",
            [file.to_string_lossy().as_ref(), table],
        )
        .expect("attach the sample index");
        conn.execute_batch(&format!(
            "CREATE VIRTUAL TABLE {table}.fts USING fts5(text, {tokenize});"
        ))
        .expect("the sample index");
        let started = Instant::now();
        conn.execute(
            &format!("INSERT INTO {table}.fts (text) SELECT text FROM temp.sample"),
            [],
        )
        .expect("fill the sample index");
        let took = started.elapsed().as_secs_f64();
        let bytes = std::fs::metadata(&file).map(|meta| meta.len()).unwrap_or(0) as f64;
        println!(
            "    a {table} index of {:.0} MB of text: {:.0} MB, built in {took:.1} s",
            sample_bytes as f64 / MB,
            bytes / MB
        );
        bytes
    };
    let words = build(
        "words",
        "tokenize = 'unicode61 remove_diacritics 2', prefix = '2 3'",
    );
    let trigram = build("trigram", "tokenize = 'trigram'");
    println!(
        "    a trigram index is {:.1}x the size of the word index",
        trigram / words
    );
    let time = |table: &str, query: &str| -> f64 {
        let started = Instant::now();
        let _rows: i64 = conn
            .query_row(
                &format!("SELECT count(*) FROM (SELECT rowid FROM {table}.fts WHERE fts MATCH ?1 LIMIT 200)"),
                [query],
                |row| row.get(0),
            )
            .unwrap_or(0);
        started.elapsed().as_secs_f64() * 1e3
    };
    for (words_query, trigram_query) in [
        ("\"rank\"*", "\"rank\""),
        ("\"error\"", "\"error\""),
        ("\"pars\"*", "\"pars\""),
    ] {
        println!(
            "    query {trigram_query}: words {:.1} ms, trigram {:.1} ms",
            time("words", words_query),
            time("trigram", trigram_query)
        );
    }
    for table in ["words", "trigram"] {
        let _ = conn.execute("DETACH DATABASE ?1", [table]);
        let _ = std::fs::remove_file(data.join(format!("sample-{table}.db")));
    }
}

/// The 50th and 95th percentiles and the most of some numbers.
struct Percentiles {
    p50: f64,
    p95: f64,
    max: f64,
}

impl Percentiles {
    fn of(values: &[f64]) -> Self {
        let mut sorted = values.to_vec();
        sorted.sort_by(f64::total_cmp);
        let at = |share: f64| {
            if sorted.is_empty() {
                return 0.0;
            }
            sorted[((sorted.len() as f64 * share).ceil() as usize).clamp(1, sorted.len()) - 1]
        };
        Self {
            p50: at(0.5),
            p95: at(0.95),
            max: sorted.last().copied().unwrap_or(0.0),
        }
    }
}

/// Every session file in `stores`, with its size and when it last changed.
fn snapshot(stores: &[Store]) -> BTreeMap<PathBuf, (u64, crate::model::Timestamp)> {
    stores
        .iter()
        .flat_map(|store| stores::survey(store).1)
        .map(|file| (file.path, (file.size, file.modified)))
        .collect()
}

/// How the session files changed between two snapshots.
#[derive(Default)]
struct Changes {
    gone: usize,
    shrunk: usize,
    /// Changed with the same size: rewritten in place.
    rewritten: usize,
    /// Longer: a session still being written.
    grown: usize,
    new: usize,
}

fn compare_snapshots(
    before: &BTreeMap<PathBuf, (u64, crate::model::Timestamp)>,
    after: &BTreeMap<PathBuf, (u64, crate::model::Timestamp)>,
) -> Changes {
    let mut changes = Changes::default();
    for (path, (size, modified)) in before {
        match after.get(path) {
            None => changes.gone += 1,
            Some((now, _)) if now < size => changes.shrunk += 1,
            Some((now, _)) if now > size => changes.grown += 1,
            Some((_, changed)) if changed != modified => changes.rewritten += 1,
            Some(_) => {}
        }
    }
    changes.new = after
        .keys()
        .filter(|path| !before.contains_key(*path))
        .count();
    changes
}

/// The CPU time this process has used, user and system.
fn cpu_time() -> Duration {
    let usage = rusage();
    let time = |value: libc::timeval| {
        Duration::from_secs(value.tv_sec as u64) + Duration::from_micros(value.tv_usec as u64)
    };
    time(usage.ru_utime) + time(usage.ru_stime)
}

/// The most memory this process has held, in bytes (macOS reports bytes).
fn peak_memory() -> u64 {
    rusage().ru_maxrss as u64
}

fn rusage() -> libc::rusage {
    // SAFETY: `getrusage` fills the zeroed struct it is given.
    unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage
    }
}

fn gb(bytes: u64) -> String {
    format!("{:.2} GB", bytes as f64 / GB)
}

fn verdict(met: bool) -> &'static str {
    if met { "met" } else { "MISSED" }
}

fn yes(found: bool) -> &'static str {
    if found { "found" } else { "-" }
}
