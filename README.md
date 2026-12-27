# Glyphaera

一座常驻的 Bevy 星盘。首片开放 **01 · 朔** 与 **02 · 弦**。主环收束归平，五个偏心子阵沿平面重排，再沿各自的切向翻折展开。月体在着色器里独立明暗变化，星犬和林鸮各自溶解、凝聚。

## 从仓库根目录运行

需要稳定版 Rust（本地验证为 1.101.0）、C++ 工具链和 Node.js 22 或以上。Linux 窗口使用 X11，离屏导出也需要图形适配器，在无显示器的 Linux CI 可用 Mesa 软件 Vulkan。

```sh
cargo run --locked -p bake
cargo run --locked -p native
```

按 **1 / 2** 或 **← / →** 选择，**Esc** 退出。可在任一拍改选。将生成的 `atlas.json`、`atlas.png` 放在同一目录，原生程序可脱离网页目录运行，例如 `target/debug/native ./my-pack`。

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
node web/build.mjs
python3 -m http.server 8080 --bind 127.0.0.1 --directory target/glyphaera
```

打开 [朔](http://127.0.0.1:8080/) 或 [弦](http://127.0.0.1:8080/?phase=02)。点击、左右键或鼠标停留 140 ms 选择，触屏点按。页面保留自然滚动。阻止 `gl/wasm_bg.wasm` 请求或关闭 WebGL2 可复验两张静帧的切换。系统要求减少动态效果时直接使用静态模式。

## 同源边界

- `art/recipe.json` 定义单页试排。烘焙器把封闭的 SVG 路径转成线性 RGB MSDF，按尺寸和标识确定排布。图集 v1 在此片只接受一张 RGBA8 无损 PNG。图页摘要、通道、UV、图元引用全部通过后才创建场景资源。
- `crates/rig` 保存目标和演出曲线。收束、重排、展开分别为 0.95、1.30、1.35 秒。改选从当前值及一阶导数续接，已归平可跳过收束。双轨从两个局部圆的切向求 Hermite 曲线，端点使用相距一个轨距的两条同心轨道。
- `crates/draw` 在同一个 Bevy App 中推进姿态。两个宿主共用相机投影、图集采样、顶点批次、wgpu 渲染管线和 `shaders/silver.wgsl`。原生宿主负责窗口输入和纹理回读，WASM 适配器负责 WebGL2 画布与桥协议。均无需计算着色器。
- `node web/build.mjs` 顺序复烘、原生定帧导出、WASM 构建和壳层装配。发布时将 `target/glyphaera/` 的同次产物整套部署到同一版本目录。构型、绘制代码、WGSL 和图集共同产生 `releaseId`。过期资源会使实时接管失败，页面保留静帧。构建目录不入库。
- `web/contracts/bridge-v1.json` 是 Rust 与 JS 共用的消息样例。限速后从弦入口改选朔，导航先更新，画面仍应为弦。引擎以可见定帧恢复，收到匹配的 `FirstFrame` 才提交带最新序号的 `TakeOver`，之后只发送 `Select`。

## 验证与取帧

```sh
cargo test --locked
node --test web/tests/handoff.test.mjs
cargo run --locked -p native -- target/glyphaera --export
cargo run --locked -p native -- target/glyphaera --frames
```

后两条命令需先烘焙。第一条导出命令生成两张 1344 × 960 WebP 和 `posters.json`。第二条额外在 `frames/` 下输出 141 张 896 × 640 PNG，按演出时间每 0.1 秒取样。第 0、38、76、104 帧依次选择弦、朔、弦、朔，最后一次发生在展开中途。采样间隔与设备帧率无关。

当前验证范围为两态、单一 WebGL2 包和静态退路。四态、WebGPU、移动端真机性能、完整图元家族及压缩对照分阶段验证。
