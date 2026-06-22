export interface AtOptions {
  /** Pin the query to logical time `t`. */
  at?: number
}

export interface HistoryEntry {
  t: number
  op: 'remember' | 'forget'
  doc?: Record<string, any>
}

export interface Collection {
  readonly name: string
  /** Insert a new note (id generated) or update an existing one (id given). Returns the stored note. */
  remember(doc: Record<string, any>): Record<string, any>
  remember(id: string, doc: Record<string, any>): Record<string, any>
  /** Tombstone a note. */
  forget(id: string): void
  /** Read a note by id, optionally at a past time. */
  read(id: string, opts?: AtOptions): Record<string, any> | null
  /** List all notes, optionally at a past time. */
  list(opts?: AtOptions): Record<string, any>[]
  /** Filter notes with a predicate, optionally at a past time. */
  find(fn: (doc: Record<string, any>) => boolean, opts?: AtOptions): Record<string, any>[]
  /** Map a function over all notes. */
  map<T>(fn: (doc: Record<string, any>) => T): T[]
  /** Full chronological version history of a note. */
  history(id: string): HistoryEntry[]
}

export interface Collections {
  add(name: string): Collection
  use(name: string): Collection
  drop(name: string): void
  list(): string[]
}

export interface CompactOptions {
  /** Copy the current log here before compacting. */
  archive?: string
}

export interface Database {
  readonly collections: Collections
  compact(opts?: CompactOptions): void
}

/** Open (or create) a database at `path`. */
export function use(path: string): Database

declare const notedb: { use: typeof use }
export default notedb
