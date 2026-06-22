use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One immutable fact in the append-only log, serialized as a single NDJSON line.
///
/// `op` is one of: `remember` (insert/update), `forget` (tombstone a note),
/// `mkcol` (create a collection), `dropcol` (drop a collection). `mkcol`/`dropcol`
/// are structural records extending the documented `remember`/`forget` format so that
/// empty collections survive a reopen and drops are persisted.
#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    t: u64,
    op: String,
    collection: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    doc: Option<Value>,
}

/// In-memory state, rebuilt by replaying the log on open.
struct Inner {
    path: PathBuf,
    file: File,
    /// The full log, in append (== ascending `t`) order. Kept in memory so that
    /// time-travel (`at`) and `history` are cheap.
    entries: Vec<Entry>,
    /// Next logical timestamp to assign.
    next_t: u64,
    /// Live state: collection -> id -> latest doc. Maintained incrementally for fast reads.
    live: HashMap<String, HashMap<String, Value>>,
    /// Known collections (sorted for stable `list`).
    collections: BTreeSet<String>,
}

/// Crockford base32 encoding of `n`, zero-padded to 13 chars (65 bits, covers u64).
/// Generated ids are monotonic in `t`, so they sort chronologically.
fn gen_id(n: u64) -> String {
    const ALPHA: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut buf = [0u8; 13];
    let mut x = n;
    for i in (0..13).rev() {
        buf[i] = ALPHA[(x & 31) as usize];
        x >>= 5;
    }
    // Safe: ALPHA is ASCII.
    String::from_utf8(buf.to_vec()).unwrap()
}

/// Returns a copy of `doc` with `id` injected as the first field.
fn doc_with_id(id: &str, doc: &Value) -> Value {
    let mut out = Map::new();
    out.insert("id".to_string(), Value::String(id.to_string()));
    if let Value::Object(src) = doc {
        for (k, v) in src {
            if k != "id" {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    Value::Object(out)
}

/// Apply a single entry to a live state map (used for both the incremental index
/// and for materializing historical state via `state_at`).
fn apply(live: &mut HashMap<String, HashMap<String, Value>>, collections: &mut BTreeSet<String>, e: &Entry) {
    match e.op.as_str() {
        "remember" => {
            collections.insert(e.collection.clone());
            if let Some(id) = &e.id {
                let doc = e.doc.clone().unwrap_or(Value::Null);
                live.entry(e.collection.clone()).or_default().insert(id.clone(), doc);
            }
        }
        "forget" => {
            if let (Some(map), Some(id)) = (live.get_mut(&e.collection), &e.id) {
                map.remove(id);
            }
        }
        "mkcol" => {
            collections.insert(e.collection.clone());
        }
        "dropcol" => {
            live.remove(&e.collection);
            collections.remove(&e.collection);
        }
        _ => {}
    }
}

fn reason<E: std::fmt::Display>(e: E) -> Error {
    Error::from_reason(e.to_string())
}

impl Inner {
    fn load(path_str: String) -> Result<Inner> {
        let path = PathBuf::from(path_str);
        let mut entries: Vec<Entry> = Vec::new();

        if path.exists() {
            let f = File::open(&path).map_err(reason)?;
            let lines: Vec<String> = BufReader::new(f)
                .lines()
                .collect::<std::io::Result<Vec<_>>>()
                .map_err(reason)?;
            let n = lines.len();
            for (i, line) in lines.iter().enumerate() {
                if line.trim().is_empty() {
                    continue;
                }
                match serde_json::from_str::<Entry>(line) {
                    Ok(e) => entries.push(e),
                    Err(err) => {
                        // A torn final line (crash mid-append) is expected and ignored.
                        // A bad line anywhere else means real corruption.
                        if i == n - 1 {
                            break;
                        }
                        return Err(Error::from_reason(format!(
                            "corrupt log at line {}: {}",
                            i + 1,
                            err
                        )));
                    }
                }
            }
        }

        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(reason)?;
            }
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(reason)?;

        let mut live: HashMap<String, HashMap<String, Value>> = HashMap::new();
        let mut collections: BTreeSet<String> = BTreeSet::new();
        let mut max_t = 0u64;
        for e in &entries {
            max_t = max_t.max(e.t);
            apply(&mut live, &mut collections, e);
        }

        Ok(Inner {
            path,
            file,
            entries,
            next_t: max_t + 1,
            live,
            collections,
        })
    }

    /// Append an entry: write the NDJSON line, fsync for durability, then update
    /// in-memory state. On crash the worst case is a torn trailing line, discarded on reopen.
    fn commit(&mut self, e: Entry) -> Result<()> {
        let line = serde_json::to_string(&e).map_err(reason)?;
        self.file.write_all(line.as_bytes()).map_err(reason)?;
        self.file.write_all(b"\n").map_err(reason)?;
        self.file.sync_data().map_err(reason)?;
        apply(&mut self.live, &mut self.collections, &e);
        self.entries.push(e);
        Ok(())
    }

    /// Materialize the live state as it was at logical time `at`.
    fn state_at(&self, at: u64) -> HashMap<String, HashMap<String, Value>> {
        let mut live: HashMap<String, HashMap<String, Value>> = HashMap::new();
        let mut collections: BTreeSet<String> = BTreeSet::new();
        for e in &self.entries {
            if e.t > at {
                break; // entries are in ascending-t order
            }
            apply(&mut live, &mut collections, e);
        }
        live
    }
}

/// A handle to a NoteDB database file.
#[napi]
pub struct Db {
    inner: Mutex<Inner>,
}

#[napi]
impl Db {
    #[napi(factory)]
    pub fn open(path: String) -> Result<Db> {
        Ok(Db {
            inner: Mutex::new(Inner::load(path)?),
        })
    }

    /// Insert (no id) or update (with id) a note. Returns the stored note with its id.
    #[napi]
    pub fn remember(&self, collection: String, id: Option<String>, doc: String) -> Result<String> {
        let parsed: Value = serde_json::from_str(&doc).map_err(reason)?;
        let mut inner = self.inner.lock().unwrap();
        let t = inner.next_t;
        inner.next_t += 1;
        let id = id.unwrap_or_else(|| gen_id(t));
        let entry = Entry {
            t,
            op: "remember".to_string(),
            collection,
            id: Some(id.clone()),
            doc: Some(parsed.clone()),
        };
        inner.commit(entry)?;
        serde_json::to_string(&doc_with_id(&id, &parsed)).map_err(reason)
    }

    /// Tombstone a note. It leaves the live index but remains in history.
    #[napi]
    pub fn forget(&self, collection: String, id: String) -> Result<()> {
        let mut inner = self.inner.lock().unwrap();
        let t = inner.next_t;
        inner.next_t += 1;
        inner.commit(Entry {
            t,
            op: "forget".to_string(),
            collection,
            id: Some(id),
            doc: None,
        })
    }

    /// Read a note by id, optionally at a past logical time `at`. Returns null JSON if absent.
    #[napi]
    pub fn read(&self, collection: String, id: String, at: Option<i64>) -> Result<Option<String>> {
        let inner = self.inner.lock().unwrap();
        let found = match at {
            Some(at) => inner
                .state_at(at as u64)
                .get(&collection)
                .and_then(|m| m.get(&id))
                .cloned(),
            None => inner
                .live
                .get(&collection)
                .and_then(|m| m.get(&id))
                .cloned(),
        };
        match found {
            Some(doc) => Ok(Some(serde_json::to_string(&doc_with_id(&id, &doc)).map_err(reason)?)),
            None => Ok(None),
        }
    }

    /// List all notes in a collection (sorted by id), optionally at past time `at`.
    #[napi]
    pub fn list(&self, collection: String, at: Option<i64>) -> Result<String> {
        let inner = self.inner.lock().unwrap();
        let owned;
        let map = match at {
            Some(at) => {
                owned = inner.state_at(at as u64);
                owned.get(&collection)
            }
            None => inner.live.get(&collection),
        };
        let mut out: Vec<Value> = Vec::new();
        if let Some(map) = map {
            let mut ids: Vec<&String> = map.keys().collect();
            ids.sort();
            for id in ids {
                out.push(doc_with_id(id, &map[id]));
            }
        }
        serde_json::to_string(&out).map_err(reason)
    }

    /// Full chronological version history of a note.
    #[napi]
    pub fn history(&self, collection: String, id: String) -> Result<String> {
        let inner = self.inner.lock().unwrap();
        let mut out: Vec<Value> = Vec::new();
        for e in &inner.entries {
            if e.collection != collection {
                continue;
            }
            if e.id.as_deref() != Some(id.as_str()) {
                continue;
            }
            let mut rec = Map::new();
            rec.insert("t".to_string(), Value::from(e.t));
            rec.insert("op".to_string(), Value::String(e.op.clone()));
            if let Some(doc) = &e.doc {
                rec.insert("doc".to_string(), doc.clone());
            }
            out.push(Value::Object(rec));
        }
        serde_json::to_string(&out).map_err(reason)
    }

    /// Create (register) a collection so it persists even while empty.
    #[napi]
    pub fn mkcol(&self, collection: String) -> Result<()> {
        let mut inner = self.inner.lock().unwrap();
        if inner.collections.contains(&collection) {
            return Ok(());
        }
        let t = inner.next_t;
        inner.next_t += 1;
        inner.commit(Entry {
            t,
            op: "mkcol".to_string(),
            collection,
            id: None,
            doc: None,
        })
    }

    /// Drop a collection. History prior to the drop remains queryable via `at`.
    #[napi]
    pub fn dropcol(&self, collection: String) -> Result<()> {
        let mut inner = self.inner.lock().unwrap();
        let t = inner.next_t;
        inner.next_t += 1;
        inner.commit(Entry {
            t,
            op: "dropcol".to_string(),
            collection,
            id: None,
            doc: None,
        })
    }

    #[napi(js_name = "listCollections")]
    pub fn list_collections(&self) -> Result<String> {
        let inner = self.inner.lock().unwrap();
        let names: Vec<&String> = inner.collections.iter().collect();
        serde_json::to_string(&names).map_err(reason)
    }

    /// Compact the log to a snapshot of current state, discarding prior history.
    /// If `archive` is given, the current log is copied there first.
    #[napi]
    pub fn compact(&self, archive: Option<String>) -> Result<()> {
        let mut inner = self.inner.lock().unwrap();

        if let Some(archive) = archive {
            std::fs::copy(&inner.path, Path::new(&archive)).map_err(reason)?;
        }

        // Build a fresh log: mkcol for every known collection, then one remember per live note.
        let mut new_entries: Vec<Entry> = Vec::new();
        let mut t = 1u64;
        for col in inner.collections.iter() {
            new_entries.push(Entry {
                t,
                op: "mkcol".to_string(),
                collection: col.clone(),
                id: None,
                doc: None,
            });
            t += 1;
            if let Some(map) = inner.live.get(col) {
                let mut ids: Vec<&String> = map.keys().collect();
                ids.sort();
                for id in ids {
                    new_entries.push(Entry {
                        t,
                        op: "remember".to_string(),
                        collection: col.clone(),
                        id: Some(id.clone()),
                        doc: Some(map[id].clone()),
                    });
                    t += 1;
                }
            }
        }

        // Write to a temp file, fsync, then atomically rename over the log.
        let tmp = inner.path.with_extension("tmp");
        {
            let mut f = File::create(&tmp).map_err(reason)?;
            for e in &new_entries {
                let line = serde_json::to_string(e).map_err(reason)?;
                f.write_all(line.as_bytes()).map_err(reason)?;
                f.write_all(b"\n").map_err(reason)?;
            }
            f.sync_all().map_err(reason)?;
        }
        std::fs::rename(&tmp, &inner.path).map_err(reason)?;

        // Reopen the append handle and rebuild in-memory state.
        let file = OpenOptions::new()
            .append(true)
            .open(&inner.path)
            .map_err(reason)?;
        let mut live: HashMap<String, HashMap<String, Value>> = HashMap::new();
        let mut collections: BTreeSet<String> = BTreeSet::new();
        for e in &new_entries {
            apply(&mut live, &mut collections, e);
        }
        inner.file = file;
        inner.next_t = t;
        inner.entries = new_entries;
        inner.live = live;
        inner.collections = collections;
        Ok(())
    }
}
