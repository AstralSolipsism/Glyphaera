import { Handoff } from './handoff.mjs'

const figure = document.querySelector('figure')
let still = document.getElementById('still')
const tabs = [...document.querySelectorAll('nav button')]
const mode = document.getElementById('mode')
const catalog = new Map([
  ['01', { frameKey: 'new', phase: 'NEW MOON', name: '01 · 朔　LABRASTRO', caption: '同轴纵深展开　/　黑曜暗月与星犬' }],
  ['02', { frameKey: 'quarter', phase: 'FIRST QUARTER', name: '02 · 弦　STRIXNOVA', caption: '偏心卫星展翼　/　冷银弦月与林鸮' }]
])
for (const [id, entry] of catalog) entry.id = id
const handoff = new Handoff(still.src.endsWith('/quarter.webp') ? '02' : '01', catalog)
let engine, canvas, timer, raf, intent

function reflect() {
  const id = handoff.choice.id
  for (const tab of tabs) tab.setAttribute('aria-pressed', tab.dataset.id === id)
  for (const key of ['phase', 'name', 'caption']) {
    document.getElementById(key).textContent = catalog.get(id)[key]
  }
}

async function showStill() {
  const choice = handoff.choice
  const img = new Image()
  img.src = catalog.get(choice.id).frameKey + '.webp'
  img.alt = catalog.get(choice.id).name
  try {
    await img.decode()
    if (!handoff.decoded(choice)) return
    still.replaceWith(img)
    still = img
  } catch (error) {
    console.warn('WebP', error)
  }
}

function choose(id) {
  clearTimeout(intent)
  if (handoff.choice.id === id) return
  const message = handoff.choose(id)
  reflect()
  if (message) {
    try { engine.receive(JSON.stringify(message)) }
    catch (reason) { fail(message.attempt, reason) }
  } else if (handoff.mode === 'static') showStill()
}

for (const tab of tabs) {
  tab.onclick = () => choose(tab.dataset.id)
  tab.onpointerenter = event => {
    if (event.pointerType === 'mouse') {
      clearTimeout(intent)
      intent = setTimeout(tab.onclick, 140)
    }
  }
  tab.onpointerleave = () => clearTimeout(intent)
  tab.onkeydown = event => {
    const direction = { ArrowRight: 1, ArrowLeft: -1 }[event.key]
    if (!direction) return
    const next = tabs[(tabs.indexOf(tab) + direction + tabs.length) % tabs.length]
    next.focus()
    next.click()
  }
}
document.getElementById('next').onclick = () => choose(handoff.choice.id === '01' ? '02' : '01')
reflect()

function fail(attempt, reason) {
  const phase = handoff.mode === 'live' ? 'runtime' : 'startup'
  const message = { type: 'Failed', attempt, phase, reason: String(reason) }
  stop(message)
}

function stop(message) {
  if (!handoff.fail(message)) return
  clearTimeout(timer)
  cancelAnimationFrame(raf)
  figure.classList.remove('live')
  canvas?.remove()
  mode.textContent = 'STILL · WEBP'
  console.warn(message)
  showStill()
  engine?.free()
  engine = undefined
}

function view() {
  const { width, height } = still.getBoundingClientRect()
  return [width, height, devicePixelRatio].join('/')
}

async function bytes(file) {
  const response = await fetch(file)
  if (!response.ok) throw new Error(file + ' ' + response.status)
  return new Uint8Array(await response.arrayBuffer())
}

async function start() {
  const attempt = 'gl-' + performance.timeOrigin
  handoff.begin(attempt)
  timer = setTimeout(() => fail(attempt, 'startup timeout'), 20000)
  try {
    await still.decode()
    await new Promise(requestAnimationFrame)
    if (handoff.mode !== 'loading') return
    canvas = document.createElement('canvas')
    const gl = canvas.getContext('webgl2', { alpha: false, antialias: false })
    if (!gl) throw new Error('WebGL2 unavailable')
    canvas.addEventListener('webglcontextlost', () => fail(attempt, 'context lost'))
    figure.append(canvas)
    const [module, json, png, index] = await Promise.all([
      import(new URL('./gl/wasm.js', import.meta.url)).then(async m => { await m.default(); return m }),
      bytes('atlas.json'), bytes('atlas.png'), fetch('posters.json').then(r => r.json())
    ])
    if (handoff.mode !== 'loading') return
    const poster = index.find(p => p.frameKey === handoff.visible.frameKey && p.id === handoff.visible.id)
    if (!poster) throw new Error('poster not in release')
    handoff.visible.releaseId = poster.releaseId
    // The image and canvas share the very same intrinsic projection and CSS crop.
    canvas.width = poster.size[0]
    canvas.height = poster.size[1]
    const loaded = await module.load(canvas, json, png)
    if (handoff.mode !== 'loading') { loaded.free(); return }
    engine = loaded
    await new Promise(requestAnimationFrame)
    if (handoff.mode !== 'loading') return
    const message = handoff.prepare(attempt, view())
    const reply = JSON.parse(engine.prepare(JSON.stringify(message), JSON.stringify(poster)))
    if (reply.type === 'Failed') return stop(reply)
    gl.finish()
    if (gl.isContextLost()) throw new Error('context lost')
    const take = handoff.firstFrame(reply, view())
    if (!take || !engine.receive(JSON.stringify(take))) throw new Error('stale first frame')
    clearTimeout(timer)
    figure.classList.add('live')
    mode.textContent = 'LIVE · WEBGL2'
    let last
    function render(now) {
      try {
        const error = engine.tick(last === undefined ? 0 : Math.min((now-last)/1000, 0.1))
        if (error) return stop(JSON.parse(error))
        last = now
        raf = requestAnimationFrame(render)
      } catch (reason) { fail(attempt, reason) }
    }
    raf = requestAnimationFrame(render)
  } catch (reason) { fail(attempt, reason) }
}

if (matchMedia('(prefers-reduced-motion: reduce)').matches) handoff.mode = 'static'
else start()
