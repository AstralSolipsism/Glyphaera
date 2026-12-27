import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { Handoff } from '../handoff.mjs'

const messages = JSON.parse(readFileSync(new URL('../contracts/bridge-v1.json', import.meta.url)))
const frames = new Map([
  ['01', { frameKey: 'new', releaseId: 'r' }],
  ['02', { frameKey: 'quarter', releaseId: 'r' }],
  ['03', { frameKey: 'gibbous', releaseId: 'r' }],
  ['04', { frameKey: 'full', releaseId: 'r' }]
])

test('ignore_retired_attempt', () => {
  const h = new Handoff('02', frames)
  h.begin('WebGPU', 'A')
  assert.deepEqual(h.prepare('A', 'desktop'), messages.prepare)
  for (const id of ['01', '02', 'bad', '01', '01']) assert.equal(h.choose(id), undefined)
  assert.equal(h.fail(messages.failed), 'WebGL2')
  h.begin('WebGL2', 'B')
  h.prepare('B', 'narrow')
  assert.equal(h.prepare('A', 'desktop'), undefined)
  assert.equal(h.firstFrame(messages.first, 'desktop'), undefined)
  assert.equal(h.fail(messages.failed), undefined)
  const current = { ...messages.first, attempt: 'B', view: 'narrow' }
  assert.equal(h.firstFrame({ ...current, releaseId: 'old' }, 'narrow'), undefined)
  assert.deepEqual(h.firstFrame(current, 'narrow'), { ...messages.take, attempt: 'B', view: 'narrow' })
  assert.equal(h.firstFrame(messages.first, 'desktop'), undefined)
  assert.equal(h.fail(messages.failed), undefined)
  assert.equal(h.firstFrame(current, 'narrow'), undefined)
  assert.deepEqual(h.choose('02'), { ...messages.select, attempt: 'B' })
  assert.equal(h.mode, 'live')
})

test('rotation requires a fresh frame for the same attempt, runtime loss goes straight to stills', () => {
  const h = new Handoff('02', frames)
  h.begin('WebGPU', 'A')
  h.prepare('A', 'desktop')
  assert.equal(h.firstFrame(messages.first, 'narrow'), undefined)
  h.choose('01')
  assert.deepEqual(h.prepare('A', 'narrow'), { ...messages.prepare, view: 'narrow' })
  assert.equal(h.firstFrame(messages.first, 'narrow'), undefined)
  assert.equal(h.mode, 'priming')
  const take = h.firstFrame({ ...messages.first, view: 'narrow' }, 'narrow')
  assert.deepEqual(take, { ...messages.take, seq: 1, view: 'narrow' })
  assert.equal(h.fail({ ...messages.failed, phase: 'runtime' }), 'static')
  assert.equal(h.mode, 'static')
})

test('two failed starts preserve the last choice across out-of-order poster decodes', () => {
  const h = new Handoff('02', frames)
  h.begin('WebGPU', 'A')
  h.choose('01')
  assert.equal(h.fail({ ...messages.failed, reason: 'startup timeout' }), 'WebGL2')
  h.begin('WebGL2', 'B')
  assert.equal(h.fail({ ...messages.failed, attempt: 'B' }), 'static')
  const old = h.choice
  h.choose('02')
  const middle = h.choice
  h.choose('01')
  assert.equal(h.decoded(old), false)
  assert.equal(h.visible.frameKey, 'quarter')
  assert.equal(h.decoded(h.choice), true)
  assert.equal(h.decoded(middle), false)
  assert.deepEqual(h.choice, { seq: 3, id: '01' })
  assert.equal(h.visible.frameKey, 'new')
})

test('take over the visible new moon with the latest choice only', () => {
  const h = new Handoff('01', frames)
  h.begin('WebGPU', 'A')
  assert.equal(h.choose('02'), undefined)
  assert.equal(h.prepare('A', 'desktop').frameKey, 'new')
  assert.equal(h.choose('03'), undefined)
  const first = { ...messages.first, frameKey: 'new' }
  assert.deepEqual(h.firstFrame(first, 'desktop'), { ...messages.take, frameKey: 'new', seq: 2, id: '03' })
  assert.deepEqual(h.choose('04'), { ...messages.select, seq: 3, id: '04' })
  assert.deepEqual(h.choose('01'), { ...messages.select, id: '01' })
  assert.equal(h.choose('01'), undefined)
  assert.deepEqual(h.choice, { seq: 4, id: '01' })
})

test('reduced motion during startup bypasses the second backend', () => {
  const h = new Handoff('01', frames)
  h.begin('WebGPU', 'A')
  h.choose('04')
  assert.equal(h.fail(messages.failed, true), 'static')
  assert.equal(h.mode, 'static')
  assert.equal(h.decoded(h.choice), true)
  assert.equal(h.visible.frameKey, 'full')
})
