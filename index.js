'use strict'

const { Db } = require('./binding.js')

/**
 * Wraps a collection name into the ergonomic note API. `find`/`map` run in JS
 * over the materialized list, so arbitrary JS callbacks work natively.
 */
function makeCollection(db, name) {
  return {
    name,

    // remember(doc) -> insert ; remember(id, doc) -> update
    remember(idOrDoc, maybeDoc) {
      let id, doc
      if (maybeDoc === undefined) {
        id = null
        doc = idOrDoc
      } else {
        id = idOrDoc
        doc = maybeDoc
      }
      return JSON.parse(db.remember(name, id == null ? null : String(id), JSON.stringify(doc)))
    },

    forget(id) {
      db.forget(name, String(id))
    },

    read(id, opts) {
      const at = opts && opts.at != null ? opts.at : null
      const r = db.read(name, String(id), at)
      return r == null ? null : JSON.parse(r)
    },

    list(opts) {
      const at = opts && opts.at != null ? opts.at : null
      return JSON.parse(db.list(name, at))
    },

    find(fn, opts) {
      return this.list(opts).filter(fn)
    },

    map(fn) {
      return this.list().map(fn)
    },

    history(id) {
      return JSON.parse(db.history(name, String(id)))
    },
  }
}

class Database {
  constructor(db) {
    this._db = db
    this.collections = {
      add: (n) => {
        db.mkcol(n)
        return makeCollection(db, n)
      },
      use: (n) => makeCollection(db, n),
      drop: (n) => {
        db.dropcol(n)
      },
      list: () => JSON.parse(db.listCollections()),
    }
  }

  compact(opts) {
    this._db.compact(opts && opts.archive ? opts.archive : null)
  }
}

module.exports = {
  /** Open (or create) a database at `path`, replaying the log into memory. */
  use(path) {
    return new Database(Db.open(path))
  },
}
