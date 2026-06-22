# NoteDB SDK Specification

---

*A Datomic and SQLite inspired embedded document database. Immutable, append-only, file-backed.*

---

## Core Philosophy

- The database is a **value**, not a mutable object
- All writes are **append-only** — nothing is ever overwritten
- The two primitives are **remember** and **forget**
- Every change is timestamped — the full history is always available

---

## Import

```js
import notedb from "notedb"
```

---

## Database

### Open

```js
const db = notedb.use("/data/db.log")
```

`db` is a handle to the database file. Replays the log on open and builds the in-memory index.

---

## Collections

Collections are namespaces for notes. They don't enforce schema.

### Add

```js
const cars = db.collections.add("cars")
```

### Use

```js
const cars = db.collections.use("cars")
```

### Drop

```js
db.collections.drop("cars")
```

Appends a tombstone for every note in the collection. History is preserved.

### List

```js
db.collections.list()
// ["cars", "posts", "users"]
```

---

## Notes

### Remember (insert / update)

`remember` is the single write primitive. It either creates a new note or updates an existing one.

```js
// Insert — id is generated
const note = cars.remember({ make: "Volvo", year: 1992 })

// Update — pass the id
cars.remember(id, { make: "Volvo", year: 1993 })
```

Every `remember` appends a new entry to the log with a monotonic timestamp.

### Forget (delete)

`forget` appends a tombstone. The note is removed from the current index but remains in history.

```js
cars.forget(id)
```

### Read

```js
cars.read(id)
// { id, make: "Volvo", year: 1993 }
```

### List

```js
cars.list()
// [{ id, make: "Volvo", year: 1993 }, ...]
```

### Find

```js
cars.find(doc => doc.year > 1990)
// [{ id, make: "Volvo", year: 1993 }]
```

### Map

Apply a function over all notes in a collection and return the results.

```js
cars.map(doc => doc.year)
// [1993, 2001, 1987]
```

---

## Time Travel

Every operation accepts an `at` option — a timestamp `t` that pins the query to a point in history.

```js
cars.read(id, { at: 5 })        // note as it was at t:5
cars.list({ at: 3 })            // all notes as they were at t:3
cars.find(doc => ..., { at: 2 })
```

### History

Returns every version of a note in chronological order.

```js
cars.history(id)
// [
//   { t: 1, op: "remember", doc: { make: "Volvo", year: 1992 } },
//   { t: 4, op: "remember", doc: { make: "Volvo", year: 1993 } },
// ]
```

---

## Log Format

Each entry in the log file is a newline-delimited JSON record:

```json
{ "t": 1, "op": "remember", "collection": "cars", "id": "abc", "doc": { "make": "Volvo", "year": 1992 } }
{ "t": 2, "op": "remember", "collection": "cars", "id": "abc", "doc": { "make": "Volvo", "year": 1993 } }
{ "t": 3, "op": "forget",   "collection": "cars", "id": "abc" }
```

NDJSON — one fact per line, human readable, trivially parseable.

---

## Compaction

When the log grows large, compact it:

```js
db.compact()
```

Writes a snapshot of current state to a new file, replaces the log. History prior to compaction is discarded. An optional archive path preserves it:

```js
db.compact({ archive: "/data/db.archive.log" })
```

---

## Summary of Operations

| Operation | Description |
|---|---|
| `notedb.use(path)` | Open a database |
| `db.collections.add(name)` | Create a collection |
| `db.collections.use(name)` | Get a collection handle |
| `db.collections.drop(name)` | Tombstone an entire collection |
| `db.collections.list()` | List all collections |
| `col.remember(doc)` | Insert a new note |
| `col.remember(id, doc)` | Update an existing note |
| `col.forget(id)` | Tombstone a note |
| `col.read(id, [opts])` | Read a note |
| `col.list([opts])` | List all notes |
| `col.find(fn, [opts])` | Filter notes |
| `col.map(fn)` | Map over notes |
| `col.history(id)` | Full version history of a note |
| `db.compact([opts])` | Compact the log |