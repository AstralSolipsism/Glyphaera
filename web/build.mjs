import { execFileSync } from 'node:child_process'
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs'
import { brotliCompressSync } from 'node:zlib'

const pack = 'target/glyphaera'
const run = (tool, ...args) => execFileSync(tool, args, { stdio: 'inherit' })
const targets = process.argv.slice(2)
if (!targets.length) targets.push('native', 'webgpu', 'webgl2')

function compress(file) {
  const bytes = readFileSync(file)
  if (!bytes.length) throw new Error('Empty output: ' + file)
  const br = brotliCompressSync(bytes)
  writeFileSync(file + '.br', br)
  console.log(file, bytes.length, 'br', br.length)
  return br.length
}

function buildNative() {
  run('cargo', 'run', '--locked', '-p', 'bake')
  copyFileSync(process.env.GLYPHAERA_FORMATION ?? 'crates/rig/formation.json', pack + '/formation.json')
  run('cargo', 'run', '--locked', '-p', 'native', '--', pack, '--export')
  const [{ releaseId }] = JSON.parse(readFileSync(pack + '/posters.json'))
  const html = readFileSync('web/index.html', 'utf8')
  writeFileSync(pack + '/index.html', html.replace('$RELEASE', releaseId))
  const shell = ['brand.svg', 'style.css', 'main.mjs', 'handoff.mjs']
  for (const name of shell) {
    copyFileSync('web/' + name, pack + '/' + name)
  }
  for (const name of ['index.html', ...shell, 'atlas.json', 'atlas.png', 'formation.json', 'posters.json']) {
    compress(pack + '/' + name)
  }
}

function buildWasm(target) {
  if (target !== 'webgpu' && target !== 'webgl2') throw new Error('Unknown build: ' + target)
  const args = ['--locked', '-p', 'wasm', '--target', 'wasm32-unknown-unknown', '--no-default-features', '--features', target]
  const out = pack + (target === 'webgpu' ? '/gpu' : '/gl')
  run('cargo', 'build', '--release', ...args)
  // Bind before the next Cargo invocation overwrites the same wasm.wasm.
  run('wasm-bindgen', 'target/wasm32-unknown-unknown/release/wasm.wasm', '--target', 'web', '--remove-name-section', '--out-dir', out)
  const file = out + '/wasm_bg.wasm'
  const raw = readFileSync(file)
  const br = brotliCompressSync(raw)
  console.log(file, 'before -Oz', raw.length, 'br', br.length)
  run('wasm-opt', '-Oz', file, '-o', file)
  if (!WebAssembly.validate(readFileSync(file))) throw new Error('Invalid WASM: ' + file)
  // Smaller bytecode can compress worse. Keep the matching uncompressed fallback.
  const optimized = compress(file)
  if (br.length < optimized) {
    console.log(file, 'publishing pre-Oz pair')
    writeFileSync(file, raw)
    writeFileSync(file + '.br', br)
  }
  compress(out + '/wasm.js')
}

for (const target of targets) {
  if (target === 'native') buildNative()
  else buildWasm(target)
}
