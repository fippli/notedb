import notedb from './index.js'
import { rmSync, existsSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const DB = join(tmpdir(), 'notedb-test.log')
const ARCHIVE = join(tmpdir(), 'notedb-test.archive.log')
for (const f of [DB, ARCHIVE]) if (existsSync(f)) rmSync(f)

let pass = 0,
  fail = 0
function check(name, cond, extra) {
  if (cond) {
    pass++
    console.log(`  ok   ${name}`)
  } else {
    fail++
    console.log(`  FAIL ${name}`, extra ?? '')
  }
}
const eq = (a, b) => JSON.stringify(a) === JSON.stringify(b)

// --- open + collections ---
let db = notedb.use(DB)
const cars = db.collections.add('cars')
check('collections.list after add', eq(db.collections.list(), ['cars']))

// --- remember (insert) ---
const note = cars.remember({ make: 'Volvo', year: 1992 })
check('insert returns id', typeof note.id === 'string' && note.make === 'Volvo', note)
const id = note.id

// --- read ---
check('read', eq(cars.read(id), { id, make: 'Volvo', year: 1992 }), cars.read(id))

// --- remember (update) ---
cars.remember(id, { make: 'Volvo', year: 1993 })
check('read after update', cars.read(id).year === 1993)

// --- list / find / map ---
cars.remember({ make: 'Saab', year: 2001 })
cars.remember({ make: 'Ford', year: 1987 })
check('list count', cars.list().length === 3)
check('find', cars.find((d) => d.year > 1990).length === 2, cars.find((d) => d.year > 1990))
check('map', eq([...cars.map((d) => d.year)].sort(), [1987, 1993, 2001]))

// --- history ---
const h = cars.history(id)
check(
  'history',
  h.length === 2 && h[0].op === 'remember' && h[0].doc.year === 1992 && h[1].doc.year === 1993,
  h
)

// --- time travel ---
const tFirst = h[0].t
check('read at t (past version)', cars.read(id, { at: tFirst }).year === 1992, cars.read(id, { at: tFirst }))
check('list at t', cars.list({ at: tFirst }).length === 1)

// --- forget ---
cars.forget(id)
check('read after forget', cars.read(id) === null)
check('list after forget', cars.list().length === 2)
check('history preserved after forget', cars.history(id).length === 3)
check('time travel still sees forgotten', cars.read(id, { at: tFirst }).year === 1992)

// --- multiple collections ---
const posts = db.collections.add('posts')
posts.remember({ title: 'Hello' })
check('collections.list', eq(db.collections.list(), ['cars', 'posts']))

// --- drop ---
db.collections.drop('posts')
check('collections.list after drop', eq(db.collections.list(), ['cars']))

// --- persistence: reopen ---
db = notedb.use(DB)
const cars2 = db.collections.use('cars')
check('reopen: live count', cars2.list().length === 2)
check('reopen: history survives', cars2.history(id).length === 3)
check('reopen: time travel survives', cars2.read(id, { at: tFirst }).year === 1992)
check('reopen: dropped collection gone', eq(db.collections.list(), ['cars']))

// --- empty collection persists across reopen (mkcol) ---
db.collections.add('empty')
db = notedb.use(DB)
check('empty collection persists', db.collections.list().includes('empty'))

// --- compaction ---
const beforeCount = db.collections.use('cars').list().length
db.compact({ archive: ARCHIVE })
check('archive written', existsSync(ARCHIVE))
const carsC = db.collections.use('cars')
check('compact: live state preserved', carsC.list().length === beforeCount)
check('compact: history discarded', carsC.history(carsC.list()[0].id).length === 1)
check('compact: empty collection survives', db.collections.list().includes('empty'))

// reopen after compaction
db = notedb.use(DB)
check('reopen after compact: live ok', db.collections.use('cars').list().length === beforeCount)

console.log(`\n${pass} passed, ${fail} failed`)
process.exit(fail ? 1 : 0)
