import { execFileSync } from 'node:child_process'
import { copyFileSync, statSync } from 'node:fs'

const pack = 'target/glyphaera'
const run = (tool, ...args) => execFileSync(tool, args, { stdio: 'inherit' })
const targets = process.argv.slice(2)
if (!targets.length) targets.push('native', 'webgpu', 'webgl2')

for (const target of targets) {
  if (target === 'native') {
    run('cargo', 'run', '--locked', '-p', 'bake')
    run('cargo', 'run', '--locked', '-p', 'native', '--', pack, '--export')
    for (const name of ['index.html', 'brand.svg', 'style.css', 'main.mjs', 'handoff.mjs']) {
      copyFileSync('web/' + name, pack + '/' + name)
    }
    continue
  }

  if (target !== 'webgpu' && target !== 'webgl2') throw new Error('Unknown build: ' + target)
  const args = ['--locked', '-p', 'wasm', '--target', 'wasm32-unknown-unknown', '--no-default-features', '--features', target]
  const out = pack + (target === 'webgpu' ? '/gpu' : '/gl')
  run('cargo', 'build', '--release', ...args)
  // Bind before the next Cargo invocation overwrites the same wasm.wasm.
  run('wasm-bindgen', 'target/wasm32-unknown-unknown/release/wasm.wasm', '--target', 'web', '--remove-name-section', '--out-dir', out)
  for (const name of ['wasm.js', 'wasm_bg.wasm']) {
    if (!statSync(out + '/' + name).size) throw new Error('Empty output: ' + name)
  }
}
