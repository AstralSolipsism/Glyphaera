import { execFileSync } from 'node:child_process'
import { copyFileSync } from 'node:fs'

const pack = 'target/glyphaera'
const run = (tool, ...args) => execFileSync(tool, args, { stdio: 'inherit' })
run('cargo', 'run', '--locked', '-p', 'bake')
run('cargo', 'run', '--locked', '-p', 'native', '--', pack, '--export')
run('cargo', 'build', '--locked', '--release', '-p', 'wasm', '--target', 'wasm32-unknown-unknown', '--features', 'webgl2')
run('wasm-bindgen', 'target/wasm32-unknown-unknown/release/wasm.wasm', '--target', 'web', '--remove-name-section', '--out-dir', pack + '/gl')
for (const name of ['index.html', 'style.css', 'main.mjs', 'handoff.mjs']) {
  copyFileSync('web/' + name, pack + '/' + name)
}
