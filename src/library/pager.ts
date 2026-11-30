// The library's list, fetched from the core a page at a time as it scrolls
// into view, so a list of thousands costs only the pages on screen.

import { useEffect, useMemo, useSyncExternalStore } from "react";

import { type Backend, BridgeError, useBackend } from "../bridge";
import type { SessionFilter } from "../bridge/generated/SessionFilter";
import type { SessionRow } from "../bridge/generated/SessionRow";

/** The rows fetched in one call. */
export const PAGE_SIZE = 100;

/** The key a session goes by in the interface: its source and id (D-75). */
export function sessionKey(row: { source: string; id: string }): string {
  return `${row.source}:${row.id}`;
}

/** Which list: the sessions a filter lists, in one project or in all. */
export type ListQuery = { filter: SessionFilter; project: number | null };

/**
 * The pages of one list that have arrived. It keeps what it has while it
 * fetches again, so a refresh never empties the list: the scroll position
 * and the selection stay where they were.
 */
export class SessionPager {
  /** How many sessions the filter lists; null until the first page. */
  total: number | null = null;
  /** Why the last fetch failed, until one succeeds. */
  error: BridgeError | null = null;
  /** Changes whenever anything above does, for `useSyncExternalStore`. */
  version = 0;

  private query: ListQuery | null = null;
  private pages = new Map<number, readonly SessionRow[]>();
  /** Bumped by each load, so a stale answer is dropped. */
  private generation = 0;
  private inFlight = new Map<number, Promise<void>>();
  private visible = { first: 0, last: 0 };
  private listeners = new Set<() => void>();

  constructor(private readonly backend: Backend) {}

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  };

  getVersion = (): number => this.version;

  /**
   * Fetches the list `query` names again: from scratch when it names another
   * list, otherwise keeping the pages on screen until their fresh copies
   * arrive.
   */
  load(query: ListQuery): void {
    this.generation += 1;
    this.inFlight.clear();
    if (
      query.filter !== this.query?.filter ||
      query.project !== this.query.project
    ) {
      this.query = query;
      this.total = null;
      this.pages = new Map();
      this.visible = { first: 0, last: 0 };
    } else {
      const shown = new Set(this.pagesOf(this.visible));
      this.pages = new Map([...this.pages].filter(([page]) => shown.has(page)));
    }
    this.error = null;
    this.changed();
    for (const page of this.pagesOf(this.visible)) void this.fetch(page);
  }

  /** Asks for the rows `first` to `last`, those on screen. */
  show(first: number, last: number): void {
    this.visible = { first, last: Math.max(first, last) };
    for (const page of this.pagesOf(this.visible)) {
      if (!this.pages.has(page)) void this.fetch(page);
    }
  }

  /** The row at `index`, once its page has arrived. */
  rowAt(index: number): SessionRow | undefined {
    return this.pages.get(Math.floor(index / PAGE_SIZE))?.[index % PAGE_SIZE];
  }

  /** The row at `index`, fetching its page when it has not arrived. */
  async row(index: number): Promise<SessionRow | undefined> {
    const page = Math.floor(index / PAGE_SIZE);
    if (!this.pages.has(page)) await this.fetch(page);
    return this.rowAt(index);
  }

  /** Where the session `key` is among the rows that have arrived, or -1. */
  indexOf(key: string): number {
    for (const [page, rows] of this.pages) {
      const at = rows.findIndex((row) => sessionKey(row) === key);
      if (at >= 0) return page * PAGE_SIZE + at;
    }
    return -1;
  }

  private pagesOf({ first, last }: { first: number; last: number }): number[] {
    const pages = [];
    for (
      let page = Math.floor(first / PAGE_SIZE);
      page <= Math.floor(last / PAGE_SIZE);
      page += 1
    ) {
      pages.push(page);
    }
    return pages;
  }

  private fetch(page: number): Promise<void> {
    const pending = this.inFlight.get(page);
    if (pending) return pending;
    const { generation, query } = this;
    if (query === null) return Promise.resolve();
    const fetched = this.backend
      .sessionPage(query.filter, query.project, page * PAGE_SIZE, PAGE_SIZE)
      .then(
        (result) => {
          if (generation !== this.generation) return;
          this.pages.set(page, result.rows);
          this.total = result.total;
          this.error = null;
        },
        (reason: unknown) => {
          if (generation !== this.generation) return;
          this.error = BridgeError.from("sessionPage", reason);
        },
      )
      .finally(() => {
        if (generation !== this.generation) return;
        this.inFlight.delete(page);
        this.changed();
      });
    this.inFlight.set(page, fetched);
    return fetched;
  }

  private changed(): void {
    this.version += 1;
    for (const listener of this.listeners) listener();
  }
}

/**
 * The pages of `filter`'s list in `project`, or in every project when null,
 * fetched again whenever `refresh` changes, such as when indexing has added
 * sessions. The component re-renders as pages arrive.
 */
export function useSessionPager(
  filter: SessionFilter,
  project: number | null,
  refresh: unknown,
): SessionPager {
  const backend = useBackend();
  const pager = useMemo(() => new SessionPager(backend), [backend]);
  useSyncExternalStore(pager.subscribe, pager.getVersion);
  useEffect(
    () => pager.load({ filter, project }),
    [pager, filter, project, refresh],
  );
  return pager;
}
