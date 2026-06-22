'use strict'

// A minimal Express app on top of notedb — the canonical use case:
// one process, one container, JSON documents served straight from the log file.
const path = require('node:path')
const express = require('express')
const notedb = require('..') // the parent notedb package

const DB_PATH = process.env.NOTEDB_PATH || path.join(__dirname, 'data', 'demo.log')
const PORT = process.env.PORT || 3000

const db = notedb.use(DB_PATH)

const app = express()
app.use(express.json())
app.use(express.static(path.join(__dirname, 'public')))

// Turn thrown errors into JSON responses.
const wrap = (fn) => (req, res) => {
  try {
    fn(req, res)
  } catch (err) {
    res.status(400).json({ error: String(err.message || err) })
  }
}

const atOf = (req) => (req.query.at != null ? { at: Number(req.query.at) } : undefined)

// --- Collections ---
app.get('/api/collections', wrap((req, res) => res.json(db.collections.list())))

app.post('/api/collections', wrap((req, res) => {
  const { name } = req.body || {}
  if (!name) throw new Error('name is required')
  db.collections.add(name)
  res.status(201).json({ name })
}))

app.delete('/api/collections/:name', wrap((req, res) => {
  db.collections.drop(req.params.name)
  res.status(204).end()
}))

// --- Notes ---
app.get('/api/collections/:col/notes', wrap((req, res) => {
  res.json(db.collections.use(req.params.col).list(atOf(req)))
}))

app.post('/api/collections/:col/notes', wrap((req, res) => {
  const note = db.collections.use(req.params.col).remember(req.body)
  res.status(201).json(note)
}))

app.get('/api/collections/:col/notes/:id', wrap((req, res) => {
  const note = db.collections.use(req.params.col).read(req.params.id, atOf(req))
  if (note == null) return res.status(404).json({ error: 'not found' })
  res.json(note)
}))

app.put('/api/collections/:col/notes/:id', wrap((req, res) => {
  const note = db.collections.use(req.params.col).remember(req.params.id, req.body)
  res.json(note)
}))

app.delete('/api/collections/:col/notes/:id', wrap((req, res) => {
  db.collections.use(req.params.col).forget(req.params.id)
  res.status(204).end()
}))

app.get('/api/collections/:col/notes/:id/history', wrap((req, res) => {
  res.json(db.collections.use(req.params.col).history(req.params.id))
}))

// --- Maintenance ---
app.post('/api/compact', wrap((req, res) => {
  db.compact(req.body && req.body.archive ? { archive: req.body.archive } : undefined)
  res.json({ ok: true })
}))

app.listen(PORT, () => {
  console.log(`notedb admin → http://localhost:${PORT}`)
  console.log(`database file → ${DB_PATH}`)
})
