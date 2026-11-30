// A long list fetched from the core a page at a time, as it scrolls into
// view, so a list of thousands costs only the pages on screen.

import { useEffect, useMemo, useSyncExternalStore } from "react";

import type { Backend } from "./backend";
import { BridgeError } from "./error";
import { useBackend } from "./index";

/** A run of a list, as the core serves it, and the list's length. */
export type Page<T> = { rows: readonly T[]; total: number };

/**
 * Fetches up to `limit` rows of the list `query` names, from `offset` on.
 * It must keep its identity between renders (define it outside components).
 */
export type FetchPage<Q, T> = (
  backend: Backend,
  query: Q,
  offset: number,
  limit: number,
) => Promise<Page<T>>;

/**
 * The pages of one list that have arrived. It keeps what it has while it
 * fetches again, so a refresh never empties the list: the scroll position
 * and the selection stay where they were.
 */
export class Pager<Q, T> {
  /** How many rows the list holds; null until the first page. */
  total: number | null = null;
  /** Why the last fetch failed, until one succeeds. */
  error: BridgeError | null = null;
  /** Changes whenever anything above does, for `useSyncExternalStore`. */
  version = 0;

  /** The list fetched, and its key: its query as JSON. */
  private query: { key: string; value: Q } | null = null;
  private pages = new Map<number, readonly T[]>();
  /** Bumped by each load, so a stale answer is dropped. */
  private generation = 0;
  private inFlight = new Map<number, Promise<void>>();
  private visible = { first: 0, last: 0 };
  private listeners = new Set<() => void>();

  constructor(
    private readonly backend: Backend,
    private readonly fetchPage: FetchPage<Q, T>,
    readonly pageSize: number,
  ) {}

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
  load(query: Q): void {
    this.generation += 1;
    this.inFlight.clear();
    const key = JSON.stringify(query);
    if (key !== this.query?.key) {
      this.query = { key, value: query };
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
  rowAt(index: number): T | undefined {
    return this.pages.get(Math.floor(index / this.pageSize))?.[
      index % this.pageSize
    ];
  }

  /** The row at `index`, fetching its page when it has not arrived. */
  async row(index: number): Promise<T | undefined> {
    const page = Math.floor(index / this.pageSize);
    if (!this.pages.has(page)) await this.fetch(page);
    return this.rowAt(index);
  }

  /** Where the first arrived row that `matches` is, or -1. */
  findIndex(matches: (row: T) => boolean): number {
    for (const [page, rows] of this.pages) {
      const at = rows.findIndex(matches);
      if (at >= 0) return page * this.pageSize + at;
    }
    return -1;
  }

  private pagesOf({ first, last }: { first: number; last: number }): number[] {
    const pages = [];
    for (
      let page = Math.floor(first / this.pageSize);
      page <= Math.floor(last / this.pageSize);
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
    const fetched = this.fetchPage(
      this.backend,
      query.value,
      page * this.pageSize,
      this.pageSize,
    )
      .then(
        (result) => {
          if (generation !== this.generation) return;
          this.pages.set(page, result.rows);
          this.total = result.total;
          this.error = null;
        },
        (reason: unknown) => {
          if (generation !== this.generation) return;
          this.error = BridgeError.from("page", reason);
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
 * The pages of the list `query` names, fetched with `fetchPage` and fetched
 * again whenever `query` or `refresh` changes. `query` should keep its
 * identity while it names the same list (`useMemo`). The component
 * re-renders as pages arrive.
 */
export function usePager<Q, T>(
  fetchPage: FetchPage<Q, T>,
  pageSize: number,
  query: Q,
  refresh: unknown,
): Pager<Q, T> {
  const backend = useBackend();
  const pager = useMemo(
    () => new Pager(backend, fetchPage, pageSize),
    [backend, fetchPage, pageSize],
  );
  useSyncExternalStore(pager.subscribe, pager.getVersion);
  useEffect(() => pager.load(query), [pager, query, refresh]);
  return pager;
}
