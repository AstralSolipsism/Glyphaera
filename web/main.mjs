import { Handoff } from './handoff.mjs'

const figure = document.querySelector('figure')
let still = document.getElementById('still')
const tabs = [...document.querySelectorAll('#phases button')]
const mode = document.getElementById('mode')
const reduced = matchMedia('(prefers-reduced-motion: reduce)')
const catalog = new Map([
  ['01', { phase: 'NEW MOON', name: '01 · 朔　LABRASTRO', caption: '同轴纵深展开　/　黑曜暗月与星犬' }],
  ['02', { phase: 'FIRST QUARTER', name: '02 · 弦　STRIXNOVA', caption: '偏心卫星展翼　/　冷银弦月与林鸮' }],
  ['03', { phase: 'WAXING GIBBOUS', name: '03 · 盈　STELLAVIUM', caption: '球壳天球结界　/　盈凸银月与群鸟星巢' }],
  ['04', { phase: 'FULL MOON', name: '04 · 望　ORBIASTRA', caption: '上下双阵生灭炉　/　皎月蚀耀与众星天球' }]
])
for (const { dataset: { id, frame } } of tabs) {
  Object.assign(catalog.get(id), { id, frameKey: frame })
}
const handoff = new Handoff(still.dataset.initial, catalog)
let active, intent

function reflect() {
  const id = handoff.choice.id
  for (const tab of tabs) tab.setAttribute('aria-pressed', tab.dataset.id === id)
  for (const key of ['phase', 'name', 'caption']) {
    document.getElementById(key).textContent = catalog.get(id)[key]
  }
}

async function showStill() {
  const choice = handoff.choice
  if (choice.id === handoff.visible.id && still.naturalWidth) return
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
  if (message) active.select(message)
  else if (handoff.mode === 'static') showStill()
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
    event.preventDefault()
    const next = tabs[(tabs.indexOf(tab) + direction + tabs.length) % tabs.length]
    next.focus()
    next.click()
  }
}
document.getElementById('next').onclick = () => {
  const index = tabs.findIndex(tab => tab.dataset.id === handoff.choice.id)
  tabs[(index + 1) % tabs.length].click()
}
reflect()

const menu = document.getElementById('menu')
const links = document.getElementById('links')
menu.onclick = () => menu.setAttribute('aria-expanded', menu.getAttribute('aria-expanded') !== 'true')
links.onclick = () => menu.setAttribute('aria-expanded', 'false')
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && menu.getAttribute('aria-expanded') === 'true') {
    menu.click()
    menu.focus()
  }
})

function view() {
  // Both layers use the poster's intrinsic size and the same centered CSS crop.
  const { width, height } = still.getBoundingClientRect()
  return [width, height, devicePixelRatio].join('/')
}

async function resource(file, signal) {
  const response = await fetch(file, { signal })
  if (!response.ok) throw new Error(file + ' ' + response.status)
  return response
}

async function loadModule(path, signal) {
  const module = await import('./' + path + '/wasm.js')
  await module.default({ module_or_path: resource(path + '/wasm_bg.wasm', signal) })
  return module
}

// Both attempts need the same atlas, even if the first module fails mid-download.
const packRequest = new AbortController()
async function loadPack() {
  const { signal } = packRequest
  const bytes = async file => new Uint8Array(await (await resource(file, signal)).arrayBuffer())
  const [json, png, index] = await Promise.all([
    bytes('atlas.json'), bytes('atlas.png'), resource('posters.json', signal).then(r => r.json())
  ])
  const { frameKey, id } = handoff.visible
  const poster = index.find(p => p.frameKey === frameKey && p.id === id)
  if (!poster) throw new Error('poster not in release')
  return { json, png, poster }
}

async function start(backend, pack) {
  const gpu = backend === 'WebGPU'
  const attempt = backend + '-' + performance.timeOrigin
  handoff.begin(backend, attempt)
  mode.textContent = 'LOADING · ' + backend
  const controller = new AbortController()
  const { signal } = controller
  const canvas = document.createElement('canvas')
  const timer = setTimeout(() => fail('startup timeout'), 20000)
  let engine, gl, raf, last

  function fail(reason) {
    const phase = handoff.mode === 'live' ? 'runtime' : 'startup'
    stop({ type: 'Failed', attempt, phase, reason: String(reason) })
  }

  function release() {
    engine?.device?.destroy()
    engine?.free()
  }

  function stop(message) {
    const next = handoff.fail(message, reduced.matches)
    if (!next) return
    clearTimeout(timer)
    cancelAnimationFrame(raf)
    controller.abort()
    figure.classList.remove('live')
    canvas.remove()
    release()
    gl?.getExtension('WEBGL_lose_context')?.loseContext()
    active = undefined
    console.warn(message)
    if (next === 'WebGL2') return start(next, pack)
    packRequest.abort()
    mode.textContent = 'STILL · WEBP'
    showStill()
  }

  function render(now) {
    try {
      const error = engine.tick(last === undefined ? 0 : Math.min((now - last) / 1000, 0.1))
      if (error) return stop(JSON.parse(error))
      last = now
      raf = requestAnimationFrame(render)
    } catch (reason) { fail(reason) }
  }

  active = {
    fail,
    select(message) {
      try { engine.receive(JSON.stringify(message)) }
      catch (reason) { fail(reason) }
    }
  }
  try {
    if (gpu) {
      if (!await navigator.gpu?.requestAdapter()) throw new Error('WebGPU unavailable')
    } else {
      gl = canvas.getContext('webgl2', { alpha: false, antialias: false })
      if (!gl) throw new Error('WebGL2 unavailable')
      canvas.addEventListener('webglcontextlost', () => fail('context lost'), { signal })
    }
    if (signal.aborted) return
    pack ??= loadPack().catch(error => {
      pack = undefined
      throw error
    })
    const [module, assets] = await Promise.all([
      loadModule(gpu ? 'gpu' : 'gl', signal), pack, still.decode()
    ])
    if (signal.aborted) return
    handoff.visible.releaseId = assets.poster.releaseId
    canvas.width = assets.poster.size[0]
    canvas.height = assets.poster.size[1]
    figure.append(canvas)
    engine = await module.load(canvas, assets.json, assets.png)
    if (signal.aborted) return release()
    const poster = JSON.stringify(assets.poster)
    const device = engine.device
    if (gpu) {
      device.lost.then(info => fail('device lost: ' + info.message))
      device.addEventListener('uncapturederror', event => fail(event.error.message), { signal })
    }

    // Repaint the frozen pose if the viewport changed while work was in flight.
    for (;;) {
      await new Promise(resolve => { raf = requestAnimationFrame(resolve) })
      if (signal.aborted) return
      const message = handoff.prepare(attempt, view())
      const error = engine.prepare(JSON.stringify(message), poster)
      if (error) return stop(JSON.parse(error))
      if (gpu) await device.queue.onSubmittedWorkDone()
      else {
        gl.finish()
        if (gl.isContextLost()) throw new Error('context lost')
      }
      if (signal.aborted) return
      const current = view()
      if (current !== message.view) continue
      const take = handoff.firstFrame(JSON.parse(engine.firstFrame()), current)
      if (!take || !engine.receive(JSON.stringify(take))) {
        return stop({ type: 'Failed', attempt, phase: 'startup', reason: 'incompatible first frame' })
      }
      clearTimeout(timer)
      pack = undefined
      figure.classList.add('live')
      mode.textContent = 'LIVE · ' + backend
      raf = requestAnimationFrame(render)
      return
    }
  } catch (reason) { fail(reason) }
}

if (!reduced.matches) start('WebGPU')
reduced.onchange = () => {
  if (reduced.matches) active?.fail('reduced motion')
}
