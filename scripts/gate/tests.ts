// The core's tests behind each guarantee the gate checks from the code:
// read-only (NFR-01), only the updater reaching the network (NFR-07),
// nothing dropped (NFR-08), nothing lost (NFR-09), rebuildable (NFR-10) and
// large input (NFR-11). Each runs by its full name, so a test
// renamed or removed fails its guarantee rather than passing unrun.

import { type Check, cargoTest, check, tee } from "./shared";

const TESTS: Record<string, { name: string; tests: string[] }> = {
  "NFR-01": {
    name: "nothing in the stores or an extra folder is changed (tests)",
    tests: [
      "indexer::read_only_tests::nothing_the_app_does_over_the_stores_and_an_extra_folder_changes_a_file_there",
      "indexer::tests::indexing_leaves_every_file_in_the_stores_as_it_was",
      "indexer::archive_tests::archiving_leaves_every_file_in_the_fixture_stores_as_it_was",
      "indexer::folders_tests::files_in_an_extra_folder_are_never_changed",
      "indexer::stores::tests::the_archive_section_reads_claude_codes_retention_and_never_writes_it",
      "reader::claude::tests::reading_the_claude_fixture_store_changes_none_of_its_files",
      "reader::codex::tests::reading_the_codex_store_changes_no_file_in_it_sqlite_side_files_included",
      "reader::codex::tests::reading_codex_titles_beside_a_live_writer_changes_no_file",
    ],
  },
  "NFR-07": {
    name: "only the updater reaches the network, and not while it is off (tests)",
    tests: [
      "update::tests::only_the_updater_can_reach_the_network",
      "update::tests::the_update_feed_and_key_are_build_configuration_and_the_feed_the_only_remote_origin",
      "update::tests::with_the_update_check_off_the_scheduler_makes_no_request",
    ],
  },
  "NFR-08": {
    name: "nothing dropped: kept, counted and shown (tests)",
    tests: [
      "reader::claude::tests::claude_plumbing_is_skipped_and_unknown_and_malformed_records_are_kept_and_counted",
      "reader::claude::tests::lines_that_are_not_claude_records_and_records_of_unexpected_shape_are_kept",
      "reader::claude::tests::an_unfinished_claude_line_is_left_for_a_later_read_that_returns_it_once",
      "reader::codex::tests::unknown_and_malformed_codex_records_are_kept_and_an_unfinished_line_waits",
      "indexer::tests::indexing_stores_the_unrecognised_and_malformed_counts_with_each_session",
      "indexer::tests::a_session_file_that_cannot_be_read_is_counted_and_the_run_goes_on",
      "db::transcript::tests::a_transcript_counts_and_serves_its_unrecognised_records_as_recorded",
    ],
  },
  "NFR-09": {
    name: "nothing lost once archived (tests)",
    tests: [
      "indexer::archive_tests::every_session_is_archived_byte_for_byte_with_its_subagents_metadata_and_tool_results",
      "indexer::archive_tests::a_session_whose_source_is_deleted_stays_archived_marked_and_reads_as_before",
      "db::search::tests::a_search_finds_archived_abandoned_and_source_deleted_text",
    ],
  },
  "NFR-10": {
    name: "rebuildable, keeping stars, tags, removals and exclusions (tests)",
    tests: [
      "indexer::rebuild_tests::a_rebuild_reads_every_session_again_from_its_store_or_its_archive_and_ends_where_it_began",
      "indexer::rebuild_tests::a_rebuild_leaves_settings_and_every_own_data_table_as_they_were",
      "indexer::rebuild_tests::a_rebuild_cut_short_by_quitting_completes_at_the_next_launch",
      "indexer::rebuild_tests::a_rebuild_keeps_a_session_whose_archive_copy_cannot_be_read_with_a_notice",
      "db::tags::tests::stars_and_tags_survive_the_source_file_being_deleted_and_a_rebuild",
      "indexer::remove_tests::a_rescan_a_relaunch_and_a_rebuild_do_not_bring_a_removed_session_back",
      "indexer::exclude_tests::an_exclusion_survives_a_relaunch_and_a_rebuild_and_including_it_reads_it_again",
    ],
  },
  "NFR-11": {
    name: "a 32 MB session and a 2 MB line read without error (tests)",
    tests: [
      "reader::claude::tests::a_32_mb_claude_session_reads_within_a_memory_ceiling",
      "reader::claude::tests::the_claude_two_megabyte_line_reads_within_a_memory_ceiling",
      "reader::codex::tests::a_generated_9_mb_codex_rollout_with_a_2_mb_line_reads",
      "reader::lines::tests::a_long_session_line_is_read_whole_and_its_buffer_released",
      "db::tests::a_2mb_tool_output_is_stored_compressed_in_the_db_and_read_back_intact",
      "indexer::tests::indexing_runs_off_the_main_thread_reports_progress_and_leaves_the_app_responsive",
    ],
  },
};

/** Runs every test above in one run, at most four at a time: a check per guarantee. */
export async function testChecks(): Promise<Check[]> {
  const names = Object.values(TESTS).flatMap(({ tests }) => tests);
  const { text } = await tee(
    "cargo",
    cargoTest("dev", names, "--test-threads=4"),
  );
  const passed = new Set(
    [...text.matchAll(/^test (\S+) \.\.\. ok$/gm)].map(([, name]) => name),
  );
  return Object.entries(TESTS).map(([nfr, { name, tests }]) => {
    const failed = tests.filter((test) => !passed.has(test));
    const detail =
      failed.length === 0
        ? `${tests.length} tests passed`
        : `failed or not found: ${failed.join(", ")}`;
    return check(nfr, name, failed.length === 0, detail);
  });
}
