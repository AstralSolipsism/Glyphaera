# Glyphaera

一座常驻的 Bevy 立体法阵。朔、弦、盈、望共用六族 44 枚原创 SVG 母版。主环收束归平、偏心节点重排、沿切线翻折展开。常规三拍分别为 0.95、1.30、1.35 秒。环径与子阵位置贯穿三拍连续变化，蕾丝和连桥分支在共面时重排。任一拍改选都沿用当前姿态和速度。收束中回选原构型时直接回展，0.95 秒后就位。

## 运行与打包

从仓库根目录运行。需要稳定版 Rust、C++ 工具链和图形适配器，Linux 窗口用 X11，离屏导出可用 Mesa 软件 Vulkan。Web 构建另需 Node.js 22+、wasm-bindgen 和 Binaryen。

```sh
cargo run --locked -p bake
cargo run --locked -p native
```

按 **1–4** 或 **← / →** 选择，**Esc** 退出。只生成图集、定帧和网页壳层可用 `node web/build.mjs native`。完整发布需跑下列命令。

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
npm install --ignore-scripts --no-save --prefix target/tools binaryen@134.0.0
PATH="$PWD/target/tools/node_modules/.bin:$PATH" node web/build.mjs
python3 -m http.server 8080 --bind 127.0.0.1 --directory target/glyphaera
```

打开 [朔](http://127.0.0.1:8080/) 或 [弦](http://127.0.0.1:8080/?phase=02)，也可指定 `03`、`04`。点击、左右键、鼠标停留 140 ms 或触屏点按。保留自然滚动。两份 WASM 可用 `webgpu`、`webgl2` 参数分别构建，运行时依次尝试 WebGPU、WebGL2、可切换的 WebP。减少动态效果直接走静态。

发布时把同次完整产物 `target/glyphaera/` 放进**新的不可变版本目录**，验证后整体切换入口。保留上一目录供已打开的页面使用。HTML 固定定帧索引的版本，壳层核对四条记录，两个引擎都用图集、构型、绘制代码和 WGSL 重算 `releaseId`。切勿在正在服务的目录原地复烘。开发用的 Python 服务直接返回原文件。复测传输量时用 HTTPS 或 localhost，按 `Accept-Encoding` 提供同名 `.br`，设置 `Content-Encoding: br`、`Vary: Accept-Encoding`，保留原 MIME，尤其是 `application/wasm`。WebP 原样发送。

## 用外部配置调整四态

以 [formation.json](crates/rig/formation.json) 为起点。原生启动、定帧导出和重放都从图集目录读取同名文件。省略文件时沿用编进程序的同一份默认配置，文件有误时返回错误。下面用已构建的程序调整弦态左翼的子阵和连桥，保留原包。

```sh
mkdir -p target/variant
cp target/glyphaera/atlas.json target/glyphaera/atlas.png target/variant/
node --input-type=module <<'JS'
import { readFileSync, writeFileSync } from 'node:fs'
const config = JSON.parse(readFileSync('crates/rig/formation.json'))
const island = config.satellites[3]
island.bearing[1] = 2.73
island.orbit[1] = 1.26
island.radius[1] = 0.225
island.chain.count = 3
config.links[0].to = 'island'
writeFileSync('target/variant/formation.json', JSON.stringify(config, null, 2) + '\n')
JS
target/debug/native target/variant --export
target/debug/native target/variant
```

在原生窗口按 **2** 查看。Web 构建默认复制同一份配置。已有两份 WASM 时，可在独立的构建目录中执行 `GLYPHAERA_FORMATION=target/variant/formation.json node web/build.mjs native` 重建定帧和壳层，复用原 WASM。配置原始字节参与 `releaseId`，仅重新排版也要重建定帧和入口。浏览器用相同的配置恢复首帧，混版时保留静态展示。

- 四列按朔、弦、盈、望排列。长度以基准主环半径为单位，角度默认弧度，`_deg` 表示度。环层的 `offset` 控制弦态水平偏移，`height` 控制望态高度，`axis_deg` 控制盈态翻折轴。子阵的 `orbit` 和 `depth` 只有朔、弦、望三列，盈态按首环半径和 `fold_deg` 极角贴球。方位角保留跨零时的展开方向。
- 默认六环依次为 `base / meridian / crown / weave / nest / bezel`，五座子阵依次为 `tip / eye / west / island / glass`。另可引用上半沙漏 `bowl` 和眼心 `iris`。`rings[].motif` 选择随环绘制的纹样，`chain` 控制子印链，`bands[].tracks` 给出字带在四态的挂位，`seat` 决定自转和透明度。
- 默认八条连桥的 `from / to` 指向上述两个不同的挂位。`power` 可常驻（`"always"`）、随重排接续（`{"lace":[false,true,true,false]}`）或跟随指定徽记展开（`{"crest":"04"}`）。`bend` 为弧张角的一半，盈态叠加 `shell_add`，结果在 0 到 π/2 之间。同一份配置的四个目标共用槽位与三拍演出。
- 浮点参数须能表示为有限的 `f32`。半径、印章尺寸和字带长度须为正。`orbits[].radius` 各列均须大于 `0.13 × 16/15`，给中途改选时的最大收缩留出余量。

## 仅换配置构建第五阵

[三角阵](crates/rig/trine.json) 是独立构型。先按上文构建图集和原生程序，再用同一个可执行文件切换资源目录。按 **1–4** 仍可在这座阵上改选月相。官网映射不变。

```sh
mkdir -p target/trine
cp target/glyphaera/atlas.json target/glyphaera/atlas.png target/trine/
cp crates/rig/trine.json target/trine/formation.json
target/debug/native target/trine --export
target/debug/native target/trine
```

用 `--frames` 代替 `--export` 可另存四态正面、38° 侧视和连续帧。在独立的工作目录中运行 `GLYPHAERA_FORMATION=crates/rig/trine.json node web/build.mjs` 即可构建含两个后端的 Web 演示包。切换配置须配套使用该包的定帧索引。

- `rings` 至少一层，首层承载外沿，末层托住月体。三角阵由外到内为辐条、字带、花窗、月框。新环用 `id` 命名，未命名的前六个位置沿用默认环名。
- `children` 按父先子后排列。每座子阵的 `id` 在全阵唯一，`parent` 引用环、已挂载的原有构件或前面的子阵。父盘半径是局部单位，`offset` 给出随父盘自转的 XYZ 偏移，`scale` 是半径比。`fold_deg` 绕局部 X 轴翻折，深度与翻折在重排时归零。`speed` 为相对父盘的自转速度（弧度/秒）。
- `frame` 直接承载顶盘、两肩和左右两盘。左盘 `west` 内挂 `gate` 和 `lyre`，右盘 `east` 内挂 `eclipse` 和 `trident`。七条 `links` 独立于层级，底部弧桥跨接 `trident → lyre`。字带、桥端均可引用嵌套节点。
- `satellites` 保留原演出的五个专用位置，按顺序取用。`orbits`、`signets` 各至多两组，`bands` 至多四条。三角阵省略前三项，仅保留两条字带。自由挂载用 `children`，数量不受原有五个位置限制。

| 挂位 | 可用图元 |
| --- | --- |
| 环的 `motif` | `"lace"` 随相位换片，`{"slice":"rosette"}` 固定一片。可选 arch、scroll、rosette、guard |
| 子阵底纹 `tile` | chart、hatch |
| 子阵中心阴刻 `seal` | latch、iris、chalice、spireSeal、hourglass、oracle、trident、eclipse、lyre、gate |
| 子阵外沿 `finial` | `{"sprite":"needle","angle":1.5708}` 从局部 +X 转到顶部。可选 needle、spire、wing、pendant |

装包时校验挂位与图集用途。直接读取 Rust 姿态的调用方可用 `pose.core()` 取得月框。`rings`、`satellites` 和定帧 `spin` 改为变长列表，`satellites` 先列专用位置再列自由子阵。`iris` 和 `bowl` 随对应构件可选，`links()`、`bands()`、`orbits()`、`signets()` 返回迭代器。

## 在环面上切割和穿插

[八份独立构型](crates/rig/drawings) 共用上面的图集和原生程序。把下例中的 `tide` 换成另一份文件名即可切换。按 **1 → 2** 观察连续变化。将 `rings[0].motif.drawing.wireframe` 设为 `true` 后重新加载，可去掉填充、印纹和角饰，保留边界、印位、断口和遮挡。做同机位对照时用 `Scene::with_formation` 在同一秒采样两态，常规定帧导出各态的时钟不同。

```sh
mkdir -p target/drawing
cp target/glyphaera/atlas.json target/glyphaera/atlas.png target/drawing/
cp crates/rig/drawings/tide.json target/drawing/formation.json
target/debug/native target/drawing
```

| 构型 | 调整项 | 观察点 |
| --- | --- | --- |
| `tide` | 主盘切圆半径 0.71 → 0.81，圆心移向右上 | 闭孔张开，五印重排，斜轴只在余区背后消失 |
| `eclipse` | 切圆由右下移至右上 | 七印沿新月渐缩，开口一侧留空 |
| `corners` | 方框外接半径 0.87 → 0.73，转角 45° → 31° | 四角锚随顶点移动，每锚两枚角饰镜像相对 |
| `fold` | 斜带 21° → 44° | 八边框断口保留，折带尖端出框，盘孔透出带身 |
| `weave` | 星尖 −22.5° → −14°，瓣径 0.95 → 0.87 | 沿星线逐交点交替上下，只有下穿段留缝 |
| `braid` | 内外径比 0.36 → 0.58，转角 0° → 30° | 从右侧接缝沿单绳绕两圈，五处交点各经过两次 |
| `clockwork` | 轴距 0.76 → 0.65，轴线转过 15° | 棘轮外缘和长短刻度可独立调整，两轮指针相对轴线反向转动 |
| `window` | 偏心孔半径 0.48 → 0.66 | 双轨透过孔洞，右上打开后，反色印纹只占剩余弧段 |

`drawing` 在环的自转平面内构图，长度以该环半径为单位。首环采用它时省去默认藤蔓，末环采用它时省去月体与徽记。圆的 `x / y / radius` 和路径的 `scale / angle_deg` 都按四态插值，原点为环心。每帧在局部平面求交，再一起翻折和投影。

- `regions` 每项从 `outer` 圆盘减去可选的 `cut` 圆盘。相离保留整盘，完全覆盖时余区为空。`fill` 为 0–1 的填充强度。`seals` 使用子印目录，按最大印位预留边距，再沿可用弧分配渐缩圆位。
- `paths` 的 `width` 用像素。`polygon` 按外接圆布点，`opening` 是首边居中断开的比例，`anchor` 是角锚半径与外接半径之比。`fold` 按点列连线，首尾重合时闭合。`star` 和 `petals` 分别生成尖角与曲瓣，`inner` 是内外径比。
- `behind` 按从零起算的区域下标裁掉被遮住的线段，孔内仍可见。`weave.with` 引用前面一条路径的下标。每对路径独立计算，沿当前路径从首个交点下穿开始交替。`gap` 是沿下穿线向两边各退让的长度。共线重叠不计入穿插。
- 多条弧穿过同一星尖时，把星线排在前面，让各弧分别引用它。按弧的走向决定哪一侧先下穿，星线在相邻两条弧处就能连续上穿或连续下穿。调整尺度和角度时，各处断口跟随实际交点。

### 单绳、传动和反色

G5 和百科 19 的线框展示不同路径之间的穿插。以下三组是独立工程演示，可沿用完整子阵的 `drawing` 和局部时钟。

- `knot.lobes` 取 3–31 的奇数，`inner` 为四态内外径比（0 到 1 之间）。每半瓣经过一个交点，隔一圈再经过同一点时上下互换。每次下穿沿绳两侧各留 `gap`，单位是挂盘半径。缩小或增加瓣数时相应减小间隙，避免切到相邻交点。线宽仍用像素。
- `gears.driver / follower` 为 18–255 齿，`scale` 是轴距，`angle_deg` 是轴线方向。给定齿数 A、B，两轮分度半径按 A∶B 分配轴距，主动轮每秒转 `speed` 弧度，从动轮相对轴线的角速度为 −A/B 倍。只改 18、30 为 24、19，速度比从 −0.6 变为约 −1.263。齿廓按 20° 渐开线折线采样并留侧隙，用于视觉联动，不模拟受力。齿距接近线宽时应减少齿数或放大挂盘。
- `ratchet.teeth` 和 `ticks.count` 至少为 3。`inner` 分别指定齿根和长刻度的半径比。每 `major` 格一长刻，须整除总格数。
- `regions[].reverse: true` 用银底深印替代普通填色，忽略 `fill`。改为 `false` 对照正色。把 `window` 的 `paths` 整体替换为下面一项，不设置 `behind`，直接检验片元开孔。孔内与外缘可见螺旋，实底不透线。

```json
[{"shape":{"spiral":{"turns":6,"inner":0.08}},"scale":[1.12,1.12,1.12,1.12],"width":3}]
```

### 参数化局部轮廓

用下文的 `--wireframes` 导出 `local-*`。编辑任一层的 `rings[0].motif.drawing.paths` 即可换形。前 16 组保留同一双环和东西挂点，单层样本统一用 0.86 的外径比。各层用独立的 `scale / angle_deg` 控制四态，阶数和步长在一次演出中固定。

| 对照（省略 local-） | shape 参数与边界 |
| --- | --- |
| polygon、step2、step3、star | `polygon.sides` 为顶点数。步长 `step` 默认 1，须为小于阶数且与其互素的正整数。七点跨 2 或 3 点产生不同星网。凹角星用 `star.tips / inner`。 |
| pair、woven | 六点跨二会提前回到起点。拆为两条相差 60° 的三角路径，分别控制断口和角度。第二条加 `"weave":{"with":0,"gap":0.026}`，六处交点依次交替。单条线的自交仍为实线。 |
| rose5、rose8 | `rose.frequency` 取 1–32 的整数。奇数 k 画 k 瓣，偶数画 2k 瓣。1 退化成偏心圆，多瓣在中心共点。 |
| cusp、loop | 内旋轮线 `hypotrochoid.lobes` 取 3–32。笔距 `reach` 以滚圆半径为单位，大于 0，趋零时近圆，等于 1 时出尖点，大于 1 时回环。 |
| loose、tight | 阿基米德螺旋 `spiral.turns` 可带小数，正负控制方向，绝对值大于 0 且不超过 32。`inner` 为起始半径比，取 [0,1)，末端不闭合。 |
| petals、buds、narrow、wide | `petals` 用余弦起伏，`arches` 用两段镜像二次曲线接尖顶。`lobes` 为瓣数（尖拱 3–32），`inner` 在 0 与 1 之间，越接近 1 留白越大。`arches.shoulder` 从 0 到 1 控制拱肩，0 时两侧为直线。 |

`local-nested` 左盘和右盘内的 `bud` 共用相同参数，`local-edited` 仅把右侧二级定义的频率从 5 改为 4。按 **1 → 2**，在 1.6 秒改选 **3**，左挂点先上移再转向下方。两边沿用各自局部坐标。样例主阵轮廓投影半径约 334 px，子阵约 120 px。缩小时应减少圈数和瓣数，螺旋相邻圈距约为投影外半径 × (1 − inner) / abs(turns)，小于线宽就会粘连。高密度曲线两两交织时求交成本随两条折线的段数乘积增加。

独立子阵按当前机位和绘制尺寸计算挂盘的等面积投影半径。从 48 缩到 24 px 时逐渐收起图集纹饰和点光，保留分界线、盘面和桥路。从 24 缩到 8 px 时内部骨架也逐渐淡出。到 8 px 时只保留父层原有的挂盘和连接。各层权重逐级相乘，放大或途中改向沿同一曲线恢复，不改变局部坐标、转动、开孔或存档。极小时即便仍有笔画提交，也可能已分辨不出。

布局和动作预检仍按 48 px 预算判断。要检查显示，先在同帧单独关闭目标层的绘制，再比较合成画面。几何不足、透明度、遮挡和可辨像素分别记录。

## 完整子阵的独立运行与嵌入

[星窗阵](crates/rig/oriel.json) 把同一份 `haven` 挂在左右两个位置。每座都有偏心月牙、五枚渐缩印、反转字环和一对弧桥锁印，月牙内再挂一座五芒双环阵 `well`。右上角的 `rose` 用两枚交织三角形围住三环。按 **1 → 3**，收束后改选 **2**，观察锁印桥随各自的外轨偏转，内层随父盘归平再展开。

在仓库根目录用已生成的图集取出独立子阵，另存一份只调快左盘的组合。分别对三个目录运行同一程序。

```sh
for name in haven oriel variant; do
  mkdir -p target/$name
  cp target/glyphaera/atlas.json target/glyphaera/atlas.png target/$name/
done
cp crates/rig/oriel.json target/oriel/formation.json
node --input-type=module <<'JS'
import { readFileSync, writeFileSync } from 'node:fs'
const score = JSON.parse(readFileSync('crates/rig/oriel.json'))
writeFileSync('target/haven/formation.json', JSON.stringify(score.formations.haven))
score.children[0].instance.rate = 3
writeFileSync('target/variant/formation.json', JSON.stringify(score))
JS
for name in haven oriel variant; do target/debug/native target/$name --export; done
target/debug/native target/oriel
```

- `formations` 的每个值都是一份完整构型。`children[].instance.formation` 从本层按名取用，向下逐层引用。各自注册环、挂点和连桥，父层通过子阵的 `id` 接桥。未展开的定义同样要通过装包校验。
- 挂点半径是子阵的单位长度，`offset / scale / fold_deg / speed` 作用于整座子阵。`instance.rate` 缩放本地时钟，默认 1，负值反向，0 冻结本地自转。各层共用同一次选择和三拍进度。嵌入时相机由最外层提供，内部各平面参与全阵遮挡排序。
- 复杂度按 `children` 顺序深度优先分配。根阵以外合计最多展开 48 个平面，环、卫星、子挂盘和上半沙漏各计一面。整座局部构型放不下时跳过该次展开。绘制时按投影面积估算挂盘的等效半径，低于 48 像素时略去内部和后代。两种收敛都保留挂盘、挂盘自身的饰件和父层连桥。
- 对照 `oriel` 与 `variant` 的 `new.webp`（同为 2.75 秒）。左盘的五印列、内星和锁印桥换位，右盘和上盘保持原姿态。游戏端可从 `Pose::instances` 按卫星下标取得预算内的局部姿态，投影尺寸只影响绘制。

## 跨盘连接与游离阵群

[八份去饰线框](crates/rig/routes) 各自独立加载。沿用上文的图集目录，把选中的 JSON 复制为 `formation.json` 即可。按 **1 → 2**，约 1.75 秒时改选 **3**，可在重排中途检查接点。正侧对照用同一时刻的 `Pose`，分别将 `yaw` 设为 0 和 38°（转为弧度）。

| 配置 | 结构与观察点 |
| --- | --- |
| `vault` | 三盘包围暗腔。2 只移 P1，3 只移 M1，4 同移。S2–S1 斜梁、S2–S3 竖梁各自贯通，前景主桥随两端移动 |
| `crossing` | 移动前盘露出偏心斜梁。右侧一对反向外切桥从大盘向小盘收束 |
| `hinge` | 只移左上枢纽，两杆共用它，外侧两盘之间留空 |
| `bough` | 四正横枝与四隅分枝共用偏心核，无外包圆 |
| `drift` | 星网沿左侧折至左下，右下 75° 缺口环不接桥 |
| `bow` | 移动底部挂点重算三盘共弧。左上三盘游离，右下两盘外切 |
| `junction` | 偏心环群围住暗盘，右上小枢纽分出三支 |
| `fork` | 2 移左端，3 移右端，支路始终落在从左端起 38% 的位置 |

- `children[].shift` 给出四态各自叠加到 `offset` 的局部 XY 位移，默认全零，随父盘自转并沿原有三拍插值。`face` 默认保留原盘面。选 `"plate"` 以实底遮住后方，`"dot"` 为实心点，`{"open":{"gap_deg":75}}` 从局部正上方留出缺口。无桥盘仅需省略对应连接。
- `links[].route` 默认沿用切向双轨，首环的 `drawing.wireframe` 开启时隐藏桥头饰件与流光。以下两种路径均沿用 `power`，不使用切向桥的 `bend / shell_add`。从 `Pose::routes()` 可获取当前实例解析后的端点及路径。
- `{"beam":{"gauge":0.03}}` 沿两盘中心连线绘制实底双轨，轨距用本阵长度单位，省略或为零时画单杆。可加 `"branches":[{"at":0.38,"to":"c"}]`，从 `from` 到 `to` 两中心之间按比例引出单杆。相交本身不产生连接。梁段按实际深度排序，同层梁先于子盘绘制。若要让直梁随翻折收口，可加 `"rim":true`。此时按投影盘缘截短梁中线，两端之间没有空隙时省略梁段。该选项仅用于无支路的梁，默认关闭，旧构型保留贯通梁。
- `{"arc":{"via":"keel","width":4.5}}` 取起点、中间挂点、终点的当帧圆心，沿三点所在平面画经过中间点的圆弧，宽度用像素。三点共线时按原顺序直连。

## 构图选材与原生光效

烘焙图集后运行 `cargo run --locked -p native --example styles -- target/glyphaera`。输出到新的 `styles/<构图>-<风格>/`，每组保留 `formation.json` 与朔态 2.75 秒的 `new.png`。对比 `star`、`rose`、`knot`、`gears` 与 `cluster` 中的缩小变体，看星尖、曲线、下穿缺口和齿隙。用 `window` 检查负形透出的斜梁，用 `vault` 检查多盘遮挡。下沿背光印见 `cluster`，切向桥沿盘缘收口。

生成器可在组合好首环为 `drawing` 的构图后、序列化前调用 `draw::dress(&mut score, draw::Style::Frost)?` 或选择 `Amber`。保留输入副本作去饰对照。该步骤递归关闭各层线框，写入局部 `style`，按原有印位数量重选区域印。无实例且局部半径至少 0.06 的实底 `plate` 也会配印。十枚印按风格错开起点，遍历完才复用。相同定义的多个实例共用选材。导出后可单独改子阵风格与印名。省略 `style` 沿用原材质。

- 只给有外圈余量的构件设 `drawing.border: true`，内图缩至半径的 80%，挂点不动。投影半径达到 80 px 时，`frost` 沿弧排符文，`amber` 铺卷草切片。偏心开孔、跨盘梁与密集刻度默认不加边饰。
- 轴心用冷银双角饰或暖金轮饰。双轨梁轨距至少 0.025 且两盘间余长超过四倍轨距时在两端加套饰。小盘细化齿线，编织线宽受断口约束。区域印位半径不足 8 px 只留轮廓，实底子印半径不足 58 px 省略环字。
- 线条和刻纹按实际覆盖写入 Bloom，阴刻保留暗纹，背光限制印面衰减。孔洞、下穿缺口和前景遮挡都沿用原有裁切与深度分层。

## 同机位构图线框

先按上文生成图集。单次导出包括 12 组 WF 对照、额外的编织与密集嵌套两组、9 组迁移留样和 18 组局部构件。所有帧均取盈态 0 秒，俯仰和偏航为零，1344 × 960，使用同一投影，不按各自外接框缩放。盈态允许经圈沿不同轴倾斜。各层只绘制轮廓、空印位、连接和遮挡，回读后转灰度。

```sh
cargo run --locked -p native -- target/glyphaera --wireframes
cd target/glyphaera
cp atlas.json atlas.png wireframes/dic-19/
../debug/native wireframes/dic-19
```

输出目录 `wireframes/` 已存在时停止，复跑使用另一个图集目录。每组的 `wire.png` 是固定采样，`formation.json` 可独立编辑。原生窗口按 **3** 看盈态，窗口时钟会继续驱动相机。网页仍可用上文的 `GLYPHAERA_FORMATION`。种子批量导出见下文。

[构图规则](crates/draw/src/generate/composition.rs) 在出样时展开为已有构型。沿弦或开放螺旋安放的每个盘位都能带一份完整局部构型，局部可再次挂阵。连接按本层端点计算。以 `e-nest` 为例，`junction` 的上盘装入整座 `vault`，其中三个前盘各有自己的几何，中心盘另用 `tide`。把任意一层的 `formations` 条目替换为另一份完整配置即可重组。运行时只读配置，无需知道参考编号。

| 对照 | 结构与迁移检查 |
| --- | --- |
| WF-01 / 02 | 同心分舱、方菱角锚。特辑 08 将分舱盘沿对角线按相邻半径之和排列，左上留空 |
| WF-03 / 05 | 偏心月牙嵌入共享枢纽。特辑 01 加割弦和双盘，13 以三圆相交围出中心，百科 02 用五段内凹共弧连接跨界盘 |
| WF-04 / E | G7 冻结前景位移，S2 的斜梁和竖梁在前盘后方独立延伸。百科 08 只看封面，以无外框错层盘群检验遮挡 |
| WF-06 / 07 | 贯穿梁、错位割弦。特辑 07 缩成单轴双极，内切与破界分居两端 |
| WF-08 / G5 | 断环折带与八瓣编织分别验证。百科 19 缩回斜瓣、展开三个带齿眼轮。沿每个星尖由左至右应为下上上下、上下下上，内折带两翼另在星臂下留缝 |
| WF-09 / 10 | 四正与四隅独立分枝，无包络圆。星座网绕心，递减月序与游离开环并存 |
| WF-11 | G6 开放螺旋各轮独立，特辑 18 改用断环和双轨链，右下半径 0.51 的盘内留空 |
| WF-12 | G10 底阵、球壳、偏心斜盘和顶冠共用竖轴。百科 20 将相切盘链嵌入倾斜底阵，只比较静态错层 |

这些是结构对照。静图不能确定真实倾角、背面走线和运动，交点共白处也无法判定上下。线框未模拟机械齿形啮合、反色块面或连续的自交绳结。百科 19 检查多条路径间的穿插。盘数、旋转和镜像不单独计作新布局。

## 多平面运动与同机位回放

`draw::motions()` 生成六份可编辑的四态构型。按上文烘焙图集，运行下例导出每组的 `formation.json`、盈态 0 秒的正面和 38° 侧视原帧。输出目录 `motions` 已存在时停止。把 `g10` 换成表中其他名称可录制相同输入，或直接用 `target/debug/native "$dir"` 操作。

```sh
cargo run --locked -p native --example motion -- target/glyphaera
dir=target/glyphaera/motions/g10
cp target/glyphaera/atlas.json target/glyphaera/atlas.png "$dir/"
target/debug/examples/motion "$dir" --record | ffmpeg -f rawvideo -pix_fmt rgba \
  -s 2688x960 -framerate 24 -i - -c:v libx264 -pix_fmt yuv420p -crf 16 g10.mp4
```

两列共用同一场景的同一时刻。每秒 24 帧，13 秒。朔起步，0.50 秒选盈，4.50 秒选弦，4.96 秒收束途中反选盈。6.25 秒选望，9.25 秒展开中改弦，9.75 秒重复选弦。按演出时钟逐帧回读，录制耗时不代表实时帧率。

| 构型 | 空间关系与观察点 |
| --- | --- |
| `g10` | 底阵绕水平轴翻开，经圈包围球心，偏心盘向右上倾斜，星冠留在竖轴。归平时底阵回到轴心 |
| `dic-20` | 斜盘改到左侧。底阵反转，局部盘链沿底阵法线错层，子盘反向倾转 |
| `swarm` | 主盘旋转，四个挂点分两组反向公转、前后分离，内印与公转反向自转 |
| `g7` | 前盘与主桥一起抬升，S2–S1、S2–S3 从盘后经过，交叠不接桥 |
| `fork` / `g8` | 独立支路固定在主梁的 38% 处。折带与中线共享两个尖端，八边框保留开口 |

子阵沿用父盘局部坐标，以下可选字段默认全零。四列按朔、弦、盈、望排列，递归子阵使用所在构型的时钟。

- `orbit_speed` 是相对父盘的公转角速度（弧度/秒）。它带动盘心和折轴，`speed` 单独控制相对自转。`axis_deg` 从随公转的局部 +X 量起。
- `unfold` 为四组三维位移，单位是父盘半径。`fold_delta_deg` 为四个相对 `fold_deg` 的附加角。两者随各态的展开权重收放，归平时全为零。`shift` 仍沿平面重排轨迹变化。改选沿用当前三拍采样与速度。

静图仅支持构图与遮挡关系。角度、速度、升降方向、时序、星冠细节和三盘错层均为工程演示假设，待动态参考校准。G7 被遮住的直梁为走向推断，分叉是独立用例。官网映射保持原样。

## 按种子出样

按像素尺寸出平面图用 [原生平面法阵](#原生平面法阵) 的 `draw::Planar::select(seed, [width, height], variant, plan)`。空间场景沿用 `draw::select(seed, playback, variant)`。静态场景选 `Playback::Static`，官网预设选 `Playback::Lunar`。`draw::sample_for(seed, playback)` 取该用途的默认成品，`draw::sample(seed)` 与 `draw::generate(seed)` 默认四态。分布可以沿螺旋、折线、散点或两翼展开，再组合偏心切割、开边、斜环与局部盘列。配饰复用冷银和暖金两种风格及图集内的印章。

### 候选准入和复查

`draw::candidates(seed, playback)` 按原序给出通过工程检查的成品与去饰构型。变体号就是 `Sample.index`，从 0 到 127，包含被拒项所占的位置。相同版本、用途、种子和变体不受请求顺序影响。

- 省略变体（`None`）时，按原序收集前三个符合用途的构型，最多尝试 128 次。不足三个时用实有数量，零个时报错。将 ASCII `variant` 和种子的 8 字节小端表示依次输入 BLAKE3，取摘要前 4 字节为小端无符号整数，对合格数量取余，按从零计的位置取出一项。这次计算独立于构图和装饰用的字节流。
- 指定 `Some(index)` 时直接定位到原流第 `32 × index` 字节，按该变体自身字节起构，只检查这一项。也能取前三项以外的变体。越界或不相容时返回原因，不替换构图。

```rust
let still = draw::Playback::Static;
let default = draw::select(30, still, None)?;
println!("candidate {}, attempts {}", default.winner.index, default.trials.len());
for index in [1, 2, 3] {
    let variant = draw::select(30, still, Some(index))?.winner;
    std::fs::write(format!("candidate-{index}.json"), variant.config)?;
}
```

自由静态流按每个原始变体自己的 32 字节起构。首字节为 `0x00..=0x1f` 时分舱或共弧，`0x20..=0x3f` 单带或正交环组，`0x40..=0x47` 跨尺度分舱，`0x50..=0x5f` 旋转对称，`0x68..=0x6f` 环带，`0x80..=0xaf` 可逐盘选材的盘群，`0xc0..=0xd7` 混合分区，`0xd8..=0xdf` 由装饰预留外弧，其余保留普通盘群。四态和显式输入沿用各自的起构规则。跨版重放请保留 `formation.json` 和图集。

自动静态生成在 `Sample.regions` 和默认导出的 `quality.json` 中记录挂点初选和定形后的盘面细纹。空路径是根，其余按挂点路径定位。`available` 列出可选操作，空列表表示已绑定选材。挂点的 `budget_px` 是估计半径，`selected` 是试调前的选择。带 `budget_strokes` 的记录给出细纹区域的剩余笔数和实测投影预算。用 `adjustments` 查实测不足与回退，用 `composition.json` 查最终分区、席位和连线，用 `trials` 查各次准入。显式输入只在指定细纹的盘内继续取数。

例如 139 号前三项依次是混合分区、两翼、单带。默认 139/1 在两翼的 `node2` 和 `node3` 各自展开混合分区，`node6` 的实投半径从 45.90 px 调到 49.00 px，保留独立子阵。固定 `--variant 1`，将导出方案的 `group.seats[2]` 改为 `"blank"`，通过 `--composition` 重建即可单独留空。席位按 `node0` 起顺排，数量必须与该变体的盘数一致。只指定连线的旧方案仍用 `cluster.links`。

自由静态生成在分层盘群和混合径向阵上先试分一次，再按实际占用定形。独立子阵沿挂载路径提出投影和外沿需求，盘面刻线、可用饰带、桥口和相邻扇区共同决定保留多少空间。相邻两区取共享顶点上的较大需求，开口仍占原角位。手配时省略根层 `group.mounts` 或 `radial.rim` 即可参与分配。给出整组外沿就固定顶点。给出挂位列表时按下文逐项处理。

自由席位初始半径不足 48 px、同一次抽样在父盘预算下可通过时，整阵优先试放其中抽样值最大的一席。先调整内层，再从父盘取空间。失败就撤回新增子阵，重新分配给原有内容。分配仍不通过则恢复初版并走原试调。已指定的空席和预算充足时的主动停止均保持。2078001/3 的 `node0/relay/north` 初估 31.19 px，初投 25.42 px，定形后 48.14 px，成为第三级独立子阵。107/3 的 `node0/9` 试放仍只有 18.49 px，撤回后 `node0/8` 和 `node1/south` 都能保留。

盘群试调按冲突移动挂盘、桥端和中继，保留连接和支路。每步用构建机位复查投影和几何。每盘、每桥合计提供四次试调机会，用尽或无法再动时还原，继续原有的局部试调、自动退空或明确拒绝。2078006/2 的首桥仍连 `node1` 和 `node2`，移开 `node0/end` 后，`node0/relay` 的独立分舱实投为 75.82 px。

`group.mounts` 可省略或按席位填写。每项 `[x, y, radius]` 固定根平面的盘心与半径，`null` 从种子位置起步并允许试调。调整后导出全部挂位，直接重放即可固定结果。显式指定的顶点、扫角、外沿和反演参数保持不变。旧 JSON 仍可读。Rust 直接构造 `Composition::Group` 或 `Composition::Split` 时分别补 `mounts: vec![]` 或 `bottom: None`。同一原号通过后可能提前进入前三，跨版复现用已保存的成品。

视觉诊断默认关闭。显式调用 `draw::compare(seed, playback)` 或 `forms.compare(seed, spin)`，在默认结果确定后才测量本次通过的各项，`winner` 与关闭诊断时相同。单独诊断已保存的静态或四态配置用 `Rating::of(&formation)`。总分和分项均不参与准入、排序、选取或重试。

- `Rating::measure` 对简化、选印和装配后的姿态做 CPU 投影。在 1344 × 960 画面按 48 px 分格，估算裁剪后的路径、切圆弧和印位墨量。`clarity` 扣除格内超过 20% 的墨量占比。`engraving` 汇总印位和可辨铭文带的有效半径，以 `r / (r + 160)` 饱和。`detached` 只看根层闭合多边形框外、无有效连接的独立印，按超出间隙相对印半径扣分。
- 静态分值为 `(0.7 × clarity + 0.3 × engraving) × (1 − 0.15 × detached)`。多姿态取各项最差值，按 75% 静态分值和 25% 的 `change` 合成。`change` 取各帧相对起点的最大分格墨量绝对差之和除以两帧总量。最后乘 100 取整。静态只看实际定帧，官网兼容模式看四张定帧。自定义演出见下文。
- 这些量用于同组比较，不能代替工程检查或美术评议。投影不还原纹理、泛光、完整遮挡和桥路墨量，无法判断留白意图、重复节奏或原速动作是否好看。演出需要多次验证，建议在出样或加载时保存 JSON，逐帧只推进场景。

用 `draw::inspect(&formation)` 复查当前用途的投影和已声明关系。加载旧档只恢复构型，缺少声明时不推断空间意图。可选的 `relations` 是数组，元素按本层挂点 ID 绑定。以下示例各自独立。

| 声明 | 复核范围 |
| --- | --- |
| `{"cell":{"seat":"north","walls":[[0,0],[0,1],[1,0]]}}` | 三对从零计的路径号和线段号指向首环的折线。要求三边闭合，共面圆盘在每边内侧，可以相切。 |
| `{"on_arc":{"seats":["traveller"],"path":0,"hub":[-0.1,0.01],"radius":0.83,"start":-10,"sweep":240}}` | 首环折线按角度等分圆弧，核对画线顶点及指定中心的平面、半径和角域。Forms 在过渡采样时同样检查。端点贴弧、途中走弦会被拒绝。此声明不改变位移插值。 |
| `{"orthogonal_rims":["meridian","crown"]}` | 两环各有单一居中无填充圆周。反色区域即使 `fill` 为零也会在成品中填满盘内，不能声明为空环。要求同心正交且有效半径不同，等径时在公共直径两端相交。只验中心线。 |
| `{"cover":["inset","outer"]}` | 手编构型可指定前后实盘，验证无穿透及投影层序后才允许这对盘心遮挡。保持其他盘和插入座的保护。 |

投影检查使用 1344 × 960。静态只查实际定帧，四态再从每态收束到归平等时取九点，各看偏航两端。检查根绘图路径中心线和盘缘，盘缘留 2 像素。保护区取盘半径的 68%，按投影连心线检查间隙，四态计入子盘自转扫掠。静态套环保留外缘检查，孔心不设保护区，挂在环上的实盘仍单独检查。共面实盘允许盘缘交叠，异面直属实盘沿公共交线验穿透。带孔环另查环壁相交，见下文「潮冠」。切向双轨、弧肋双轨、直梁中线与双轨各取 41 点，中心梁和接圈梁仅豁免自己的端盘。接圈梁仍查失活、倒向与中点遮挡。梁上支路从分叉点到目标取 41 点，只豁免支路自己的目标盘，主梁仍须避开它。三点弧桥沿实际绘制的两段弧各查 48 条弦的端点，豁免三个挂点。三点共线时按两条直段各查 41 点。

`unscreened` 表示缺少可判定的几何或检查能力，例如用实心区域声明空环。此类候选不入选。检查只覆盖指定关系和采样时刻，不保证连续区间、任意遮罩与孔槽、跨实例穿插、线宽光晕或自定义视角。

### 按原号追踪生成决策

给原生 `--samples` 追加 `--diagnostics`，每粒种子的输出目录会多一份 `decisions.json`。拒绝时也写入，原有的 `failure.txt`、退出码和停止顺序保留。下例从已烘焙的图集开始，顺取两段种子的前三个合格项，再单取指定构图、穿心桥修复例和一个仍被拒的原号。

```sh
dir=target/decisions
mkdir "$dir"
cp target/glyphaera/atlas.json target/glyphaera/atlas.png "$dir/"
target/debug/native "$dir" --samples 2078000 16 --static --diagnostics
target/debug/native "$dir" --samples 2092400 6 --static --diagnostics
printf '%s\n' '{"split":{"north":{"split":{"north":{"rail":{}}}}}}' > "$dir/input.json"
target/debug/native "$dir" --samples 15 1 --static --composition "$dir/input.json" --variant 0 --diagnostics
target/debug/native "$dir" --samples 2078006 1 --static --variant 2 --diagnostics
target/debug/native "$dir" --samples 2078013 1 --static --variant 5 --diagnostics
```

默认选取看 `samples/<种子>/`，单取看 `samples/<种子>-<原号>/`。在 `--static` 后加 `--explore 0` 可在 `samples/explore/<种子>/` 取回同一前缀的全部成品。库调用也能选用 `draw::Source::Plan`、`draw::Source::Intent` 或 `draw::explore_with_log`。每次调用重置记录，关闭时传 `None`。既有 `select` 接口保持可用。

```rust
let mut log = draw::DecisionLog::default();
let source = draw::Source::Free(draw::Playback::Static);
let result = source.select(2078006, Some(2), Some(&mut log));
std::fs::write("decisions.json", serde_json::to_vec_pretty(&log)?)?;
assert_eq!(result?.winner.index, 2);
```

- `seed`、`source` 和 `winner` 标识输入和选中原号。`attempts` 按访问顺序排列，单取时以 `variant` 为准。`origin` 区分分层构图、单带或正交环组和旧盘群。`root_input` 保留展开前的方案。空路径指根，挂点路径用 `/` 分隔。
- `choices` 区分指定、预占、估算不足、抽样停止和抽样通过。`budget_px` 估计挂载半径，`plate_px` 估计裸盘半径。只有实际抽样才有 `draw_px`。用 `selected` 分辨停止、留空和转为细纹，`ink` 只记录实际展开的笔画选择。`withdrawn_by` 指向撤掉本次选择的席位。
- `planning` 按试放顺序列出额外请求 `request`、父级分配 `allocation`、内层调整 `changes` 和试投 `trial`。失败时保留原因、冲突及该次盘群试调，成功后的独立层次以 `final` 为准。
- `initial` 是初版。盘群试调时，`placement` 逐步给出缺口或冲突和试调投影，末步的 `action` 为采纳（`accept`）或回滚（`reset`）。`adjustments` 逐次列出缺口、由近到远检查的边界、撤掉的子树和重建的 `trial`。每次以上一份保留的构图为起点，`keep_static` 放弃本次试调。`fitted` 是完成分层调整的构图。独立子阵按半径 48 px 检查。旧盘群的后置简化另列在 `pruned`。
- `projection` 按构建机位列出各席的盘半径 `px` 和相对画面中心的 `center_px`（向右、向上为正），`yaw` 用弧度。未执行的阶段为 `null`，撤掉的后代只在撤除前有读数。
- `swept_trial` 按 38° 侧视逐层取偏心子盘转到远端时的半径和盘心。上例 `15/0` 的 `north/north` 两次试调分别为 44.12 px、盘心 (172.72, 51.75) 和 52.24 px、盘心 (71.72, 102.33)。`fitted` 沿用最后采纳的 `trial`，在构建机位的半径为 61.46 px。
- `rejection` 保留首个工程拒绝，`conflict` 标明局部路径、涉事挂点和触发检查的连线或关系。桥号与支路号从 0 起算。试调中的冲突跟随各次调整。`final` 记录合格构图的实投、结构和成品字节摘要。条件不符另记 `mismatch`。记录不参与抽样、准入或选取。

### 游戏静态构图的条件、定向与探索

只给种子时，`draw::sample_for(seed, Playback::Static)` 取当版自由池的默认成品。条件查询、定向构造和探索共用它的变体号与工程检查，互不保存浏览状态。

```rust
let intent = draw::Intent {
    multi_center: Some(true),
    theme: Some(draw::Style::Frost),
    ..Default::default()
};
let found = intent.select(12, None)?.winner;
let same = intent.select(12, Some(found.index))?.winner;
assert_eq!(same.config, found.config);
let guided = draw::Source::DirectV1(intent).select(2092403, Some(4), None)?.winner;
assert_eq!(guided.index, 4);
let page = draw::explore(12, 3)?;
let original = draw::select(12, draw::Playback::Static, Some(page.initial))?;
assert_eq!(original.winner.config, draw::sample_for(12, draw::Playback::Static)?.config);
```

条件按定形、简化后的独立子阵判断。`multi_center` 要求根层至少挂两个独立子阵，`intricate` 要求至少有一支在子阵内再挂子阵，`eccentric` 要求根层直属子阵按盘面积加权的盘心偏离原点超过根半径的 10%。空座、桥接点和盘内刻线不计入。设为 `false` 取反，省略则不限。`theme` 可选 `frost` 或 `amber`，只换装配。按原顺序取前三个满足条件的合格项，仍按种子选取。指定编号时只查这一项。`trials` 中 `intent mismatch` 指出首个不符条件，工程拒绝保留原原因。128 次用尽仍未命中时分别报告两类数量。

`--intent` 在自由流上查询。`--direct-v1` 读取相同字段，在分配前预留中心、内层分舱或偏心空间。旧式起点用该原号的盘群布置，径向阵可把分成两席的扇区让给完整的承载弧。只给主题时沿用自由构图。定向结果仍按实际结构过检，条件冲突或预算不足会失败，指定原号不会改取相邻项。撤回定向输入即可回到自由流。

探索先保留自由池及默认编号 `initial`，再向前浏览，直到多找到指定数量的新组合或用尽 128 个位置。同一粒种子内按根分布、直属子阵数、最大嵌套深度、是否偏心记录覆盖。`discoveries` 只列自由池以外首次出现的组合编号。`trials` 按原始编号列出实际结构或失败原因，`samples` 按原序保留所有合格项，包括重复项。增加请求数会保留原有前缀。覆盖只决定何时停止浏览，单取用原始编号，无需历史。建议在出样时生成，跨版本重放用保存的 `formation.json` 和配套图集。

```sh
dir=target/glyphaera
printf '%s\n' '{"eccentric":true,"multi_center":true,"intricate":true,"theme":"frost"}' > target/intent.json
target/debug/native "$dir" --samples 12 1 --static
target/debug/native "$dir" --samples 12 1 --static --intent target/intent.json
target/debug/native "$dir" --samples 12 1 --static --explore 6
target/debug/native "$dir" --samples 12 1 --static --variant 9
target/debug/native "$dir" --samples 12 1 --static --intent "$dir/samples/intent/12/intent.json" --variant 15
target/debug/native "$dir" --samples 2092403 1 --static --direct-v1 target/intent.json --variant 4 --diagnostics
```

在新的输出目录中，`samples/12` 默认取 2 号，`samples/intent/12` 取 15 号。`samples/explore/12/exploration.json` 记录新增 3、4、5、6、8、11 号，各成品按编号分目录。9 号与 3 号结构组合相同，仍可独立取回。探索目录的 `quality.json` 用 `nearEarlier` 标注同种早先骨架近似的编号，10 号连桥穿过盘心的拒绝记录留在 `trials[10]`。各入口的成品都可直接加载静帧，交给 `--show` 时另做动作预检。

同一份输入在 2092403/4 用 `--intent` 会报多中心不匹配，定向生成得到两中心、两级分舱。输出位于 `samples/direct_v1/2092403-4/`。用同版程序、新目录、相同种子及原号，将 `direct_v1.json` 传给 `--direct-v1` 可重放含主题的输入。`quality.json` 和诊断的 `source` 均标出 `direct_v1`。单独使用 `--composition` 可编辑定形后的几何。

### 旋转、镜像与单席破缺

静态变体首字节高四位为 5 时，在 3 至 8 个扇区间选择，决定是否镜像，再选择整圈重复、单席内收、留空或独立选材。破缺席按可用半径重新取材，保留原有桥臂。分舱、共弧和盘群内也可展开旋转对称。

显式 `orbit.seats` 的长度决定阶数（2 至 8），从 0 起逆时针编号。主盘以编号为挂点 ID，每隔 360° / 阶数放置一组。`insert` 沿径向旋转同一份盘或绳结，`local`、`split` 和 `rail` 沿用各席子流。`mirror` 把左中继及其两段盘缘梁沿本席径向反射到右侧。镜像约束作用于布局与桥路，内部纹样可保留自己的方向和交织顺序。

固定 15/0 与六份相同选材，在空目录中逐项复跑。每次比较 `samples/15-0` 的 `wire.png` 和 `static.png`。

```sh
for mode in rotate mirror inset vacant; do
  dir=target/orbit-$mode
  mkdir -p "$dir"
  cp target/glyphaera/atlas.* "$dir/"
  node -e '
    const mode = process.argv[1], seats = Array(6).fill("insert")
    if (mode === "vacant") seats[2] = null
    const orbit = { seats, mirror: mode !== "rotate" }
    if (mode === "inset") orbit.inset = 2
    console.log(JSON.stringify({ orbit }))' "$mode" > "$dir/input.json"
  target/debug/native "$dir" --samples 15 1 --static --composition "$dir/input.json" --variant 0
done
```

以 `mirror` 为基准，`inset` 把 2 号盘心距从 0.79 缩到 0.66，外圈和两条入盘梁随动。`vacant` 用 `null` 一起去掉该席、外圈、两处中继和四条梁，保留其余席的角度与编号。`"blank"` 则保留空盘与桥。内收指向空缺或越界时输入报错。

### 在盘面内递归生印

用 `imprint` 指定一幅盘内图形。它可以单独成图，也能放在分舱、共弧、环带或径向盘的席位里。下面固定 2072005/2 的五向镜像和 20 条梁。把席位改回 `"insert"` 即可对照原有重复取材。

```sh
dir=target/imprint
mkdir -p "$dir"
cp target/glyphaera/atlas.* "$dir/"
node -e 'const seats = Array.from({length:5}, () => ({imprint:{sectors:5}}))
  console.log(JSON.stringify({orbit:{mirror:true,seats}}))' > "$dir/input.json"
target/debug/native "$dir" --samples 2072005 1 --static --composition "$dir/input.json" --variant 2
```

- `sectors` 取 3–8，首圈等分。加 `"gap":2` 可空出本盘从 0 起的第 2 号印位。种子、变体和挂点路径决定各印的星尖与内径、是否继续分出 3–6 枚印，以及哪一处留空。删一枚会连同其后代消失，其他印位的角度与取数保持不变。每代半径缩为 0.24 倍，按最小挂盘预算，第二圈停止分支。
- 整幅图随所在盘转动。保存的圆区和星形路径共用一个平面，`star.center` 是盘内坐标，默认居中。各图元的 `min_radius_px` 按所在绘图盘的等面积投影半径比较，旧档默认 0，不额外衰减。非零下限到其 1.25 倍之间平滑淡入。小印半径从 10 缩到 8 px 时收起星线和随附点光，从 3.75 缩到 3 px 时收起印圈。需要独立时钟、翻折或接桥的结构继续用子阵，按挂盘投影逐层简化。
- 不传 `--composition` 时，共弧、旋转对称和普通盘群都可取到递归纹样。分别单取 29/0 的 `start`、9/2 的 0 号席和 0/3 的 `node3` 查看。跨版重放用保存的 `formation.json` 配套图集，新字段需要新版绘制端。

### 从挂盘继续到细纹

运行 `target/debug/native target/glyphaera --samples 42 1 --static`。默认 42/2 沿三道梁连接四盘。`node0` 挂七分印阵，`node1` 分舱，`node2` 挂局部阵，`node3` 调整到 49 px 并保留独立子阵。沿 `node1/north/ink` 看北舱如何继承舱壁，两侧内切圆各得一个地址，`/0` 主动停止，`/1` 落星。南舱另起分舱，`south/ink/0` 再分，两个小区因不足 8 px 停止。

- `{"etch":{"budget":12}}` 只用实心空盘。分舱把内切圆交给下一层，环列把中心星以外的等角圆区交给下一层。每个地址独立选停止、落星、分舱或环列，有父规则时也能沿用或转 90°。每次落笔占一笔，余量按地址均分，余数顺排。空位保留份额。自动每盘最多 12 笔，余量为零或区域投影半径不超过 8 px 就停止。
- 固定 `--variant 2`，用 `--composition` 读改过的 `composition.json`。把 `group.seats[1].split.north.etch.budget` 改为 1 只收起北舱内星，改为 0 等同留空。改整个 `north` 为 `"insert"` 则会为独立子阵上调舱顶，其他盘和桥保持原位。
- 成品把路径存在 `children[].etch`，与挂盘共用姿态和时钟，不新增桥端。光点随演出相位和所在分支自转沿笔画弧长前进，线和光在区域半径 10 到 8 px 间一起淡出。运行时直接绘制保存的路径。缺少该字段的旧档按空列表读取，含细纹的新档需配新版绘制端。

### 固定盘位改接

自动盘群（变体首字节高四位为 8 至 10）和共弧按变体和本层挂点 ID 单独取数。新盘可以先游离、接一处或接两处已有盘。两盘之间有空隙才能架设盘缘梁。已有梁两端和新盘都没有内层挂点时，可改成梁身分叉或经原终点的三点弧。

子阵从属看 `children[].instance`，共轨看 `relations[].on_arc`，显式连接看各层 `links`。把梁上分叉点当作接点，把三点弧按 `via` 拆成两段。线条相交、共轨、盘缘交叠都不自动添边。单取 265/2、14/2 查看梁身分叉，44/4 的弧桥从 0 经 3 到 5。

```sh
for seed in 14 139 64 320; do
  target/debug/native target/glyphaera --samples "$seed" 1 --static
done
mkdir -p target/redirect
cp target/glyphaera/atlas.* target/redirect/
node --input-type=module <<'JS'
import { readFileSync, writeFileSync } from 'node:fs'
const plan = JSON.parse(readFileSync('target/glyphaera/samples/320/composition.json'))
plan.rail.links[3].from = 'relay'
writeFileSync('target/redirect/input.json', JSON.stringify(plan))
JS
target/debug/native target/redirect --samples 320 1 --static --composition target/redirect/input.json --variant 0
```

320/0 的末桥从 `start → end` 改为 `relay → end`，三角回路、挂点、双舱和图案不变。`rail.links` 省略或留空都保留共轨而不连桥。根盘群用 `{"cluster":{"links":[]}}` 指定游离，也能填入上文的桥路。每层只引用本层挂点。固定原始变体号再改接，盘群外框会按改后的桥路重新计算可用空段。旧构型直接载入，种子重算须区分生成器版本。

显式 `cluster.links` 可引用本层环（`base`、`meridian`）和子盘（`node0` 至 `node6`）。端点、分叉目标和弧桥中继都按实际挂点解析。若盘位不足、第二环未生成或被外框裁去，`trials` 将缺少所需挂点的变体记为 `missing cluster mount`。省略变体号时保留已通过项并继续收集，指定变体号时只检查该项。非法挂点名和非法桥参数直接报错。

旧版 40/16 导出的 `cluster` 方案省略变体号重算，前三个合格变体为 1、6、16，单取 3 缺盘。用下面的接环方案重算 28 号，前三个合格变体为 0、15、19。单取 1 未生成第二环，单取 2 在拟合外框时裁去第二环，两者均因缺挂点失败。

```json
{"cluster":{"links":[{"from":"meridian","to":"node0","power":"always","route":{"beam":{"gauge":0.035}}}]}}
```

### 原生平面法阵

烘焙图集并构建原生程序后，给 `--samples` 传入目标宽高。以下命令先连续出样，再指定 15 号的第 0 个变体，最后从成品重新出图。

```sh
mkdir -p target/print
cp target/glyphaera/atlas.* target/print/
target/debug/native target/print --samples 2078000 16 --planar 1344 960
echo '{"split":{"north":{"split":{"north":{"rail":{}}}}}}' > target/print/plan.json
target/debug/native target/print --samples 15 1 --planar 1344 960 --composition target/print/plan.json --variant 0
target/debug/native target/print --export-planar target/print/samples/planar/15-0/planar.json
```

- 自由生成从交织双框、绳结、共弦分舱和开弧起构。按短边定整阵尺度，面积留给内切圆、角隙和开口。线宽按目标像素计算，小图收起细刻、印章和字带。平面选号沿用原号、前三个合格项和默认抽取规则，独立检查轮廓、遮罩、印位与下穿间隙。相交、相切和按顺序覆盖均可保留。机位、运动和施法不参与，`--planar` 与 `--static`、`--cast` 分开使用。
- 用 `--composition` 指定 `{"frame":4}`、`{"knot":5}` 或 `{"rail":{"sweep":245}}`。双框至少三边，绳结取 3 到 31 的奇数瓣。沿用 `split` 和 `rail` 的嵌套写法，可用 `"blank"`、`"insert"`、`"local"` 留空、嵌盘或按地址起构。空间连桥和其他空间方案会报错。15/0 在 336×240 下的 `north/north/traveller` 容不下盘缘，单取会留下 `failure.txt`。
- 输出在 `samples/planar/<种子>`，指定原号时追加 `-<原号>`。目录已存在时不覆盖，同号更换尺寸或方案请另备目录。`quality.json` 记录尝试、拒绝原因和原号，显式方案另存 `composition.json`。`planar.json` 保存定形的有序图层，随同版 `atlas.json` 和 `atlas.png` 一起保留。用 `Planar::parse` 或 `--export-planar` 直接重放，后者重写成品文件旁的 `planar.png` 和去饰图 `wire.png`。旧 `formation.json` 继续用原入口。
- 成品的 `center` 相对画布中心，向右、向上为正，和 `radius`、路径 `width` 一样以像素计。每层可用 `cover` 盖住底下的圆区，再画 `detail` 和 `drawing`。图内仍用单位圆局部坐标，复用 `Drawing` 的路径与区域语法，四值通道取首值。`behind` 引用本图的遮罩区域，`weave.with` 只能引用前序路径。去饰保留同一轮廓、遮盖、孔和交织顺序，去掉附加细纹、字带与印章。
- 平面 `behind` 裁掉遮罩内的整幅笔画，孔比笔画窄时仍能透线。`gap` 按挂盘半径计，表示下穿线从交点向每侧退让的弧长。生成绳结时按交角调整退让量。生成与重放都会检查两侧圆头到上穿线的实际距离，预留两股线各自的半宽和合计 1 px 的抗锯齿边缘，放不下时报告对应图层和笔画。普通相交和相切无须留缝。

### 原生静态 3D

烘焙并构建原生程序后，在新目录生成一个转视批次和一份指定骨架，再从成品独立重放。

```sh
mkdir -p target/space
cp target/glyphaera/atlas.* target/space/
echo '{"yaw_deg":[0,38]}' > target/space/turn.json
target/debug/native target/space --samples 2078000 16 --spatial target/space/turn.json --diagnostics
echo '{"yaw_deg":[0,38],"spine":{"count":5,"sweep_deg":245,"rise":0.8,"apex":0.30,"incline_deg":-18}}' > target/space/helix.json
target/debug/native target/space --samples 15 1 --spatial target/space/helix.json --variant 0 --diagnostics
dir=target/space/samples/spatial/15-0
cp target/space/atlas.* "$dir/"
target/debug/native "$dir" --export
```

- `yaw_deg` 是标准 1344×960 机位的起止偏航角，各在 ±180° 内。`[38,38]` 只看一个固定角度。区间沿数值方向含两端、每步至多 1°，逐次检查裁切、遮挡、穿插、接圈梁和子阵的静止投影，不能保证采样点之间无冲突。首角写入静态 `formation.json`，转视只改观察角，不启动旋转或形变。
- 省略 `spine` 由种子给出骨架。指定时，`count` 为 3 至 8 个外座，`sweep_deg` 为 120° 至 360° 的扫角，`rise` 为首尾轴向高差（±1.2），`apex` 为极点相对中面的高度（±0.6），长度以基环半径为单位。`incline_deg` 是基环倾角（±90°）。零高差整圈带正交套环，开弧为扇面，有高差时沿渐缩螺线排座。极点到中面基圆的斜边长取 0.85，极点越高，基圆越小。空间近邻决定盘径与连边，曲面法向和来梁决定挂盘与刻纹朝向。
- `Source::Spatial(request).select` 沿用原号 0 至 127、前三个合格项和种子抽取规则。`--variant` 只验指定原号。输出在 `samples/spatial/<种子>`，指定原号时追加 `-<原号>`。换机位或骨架请另备目录。`spatial.json` 保存请求，`quality.json` 记录原号，`--diagnostics` 在 `decisions.json` 记录各次骨架、分配和拒绝位置。失败保留 `failure.txt`。
- 同版图集与 `formation.json` 即可重放。用 `Spatial::inspect` 按给定机位复核已加载的静态阵，不重排或换号。`--spatial` 独立于 `--planar`、旧 `--static` 和 `--cast`。旧档省略 `yaw_deg` 时仍取原时钟机位。

### 给原生平面和空间成品挂动作

沿用上面两个批次的静态成品和图集。两边可分别看静止、只自转、手选形态、按事件演出。同号在两个生成器中独立选号。

```sh
p=target/print/samples/planar/2078000/planar.json
s=target/space/samples/spatial/2078000
spin=apps/native/examples/spin.json
show=apps/native/examples/cast.json
target/debug/native target/print --forms --planar "$p" --none
target/debug/native target/print --forms --planar "$p" --none "$spin"
target/debug/native target/print --forms --planar "$p" --auto
target/debug/native target/print --show --planar "$p" --auto "$show"
target/debug/native target/space --forms --spatial "$s/spatial.json" "$s/formation.json" --none
target/debug/native target/space --forms --spatial "$s/spatial.json" "$s/formation.json" --none "$spin"
target/debug/native target/space --forms --spatial "$s/spatial.json" "$s/formation.json" --auto
target/debug/native target/space --show --spatial "$s/spatial.json" "$s/formation.json" --auto "$show"
```

用 ← → 选目标，Enter 依次进入 `rise → fan → lean`。事件模式按 C 蓄力，可在途中按 R 释放，两秒后回收。Esc 退出。任一 `--auto` 可换成形态文件，命令末尾可追加自转文件。下面的双向两态图可直接用于 2078000 平面成品，试着在进入 `open` 后立即切回 `rest`。

```json
{"initial":"rest","redirect":"target","seconds":1.2,"forms":{
  "rest":{"to":["open"]},
  "open":{"regions":{"relay":[0,0,36,20],"start":[42,55,0,30]},"to":["rest"]}
}}
```

- **平面**用 `Planar::parse` 或 `Planar::select` 的成品。每个 `regions` 键是图层地址，空串为根。四值依次为父层坐标内的水平、垂直位移（像素）、绕父心公转和本层自转（度）。下层沿斜杠地址继承变换，遮罩、印章和编织缺口随图层移动，绘制顺序固定。自动动作按相对半径和距离收拢、绕行。用 `placements()` 读当前地址、像素中心和弧度。持续自转的 `primary` 作用于首层，`others` 作用于其余各层，父子转角叠加。
- **空间**用 `Spatial::scene(&formation)` 按请求的首角显示，并沿整个偏航区间检查后续动作。形态沿用下文的 `offsets` 等挂点语法。自动动作依据座位、轴向高差和接梁关系内收、抬升、反向翻折。仅需正视时传 `{"yaw_deg":[0,0]}`。转视预检通过的动作可以直接交给该区间内的固定机位。
- **游戏接入**用 `set_rotation(Some(rotation))?` 开启或替换自转，传 `None` 关闭。显式图与自转一起使用时，先用 `set_forms(forms)?` 挂图，再开启自转。自动图先开启所需自转，再用 `set_cast()?` 按该运动拟合，返回的 `Forms` 可直接重放。手选用 `select_form` 和 `advance`，接事件时由 `Show::tick` 推进时钟。静态档不写入播放状态。
- **卸下形态**时调用 `clear_forms()?`。原构图能单独自转时，卸图后沿用当前相位。若单独自转会越界或遮挡，调用返回错误，保留原图、目标、在途动作和自转相位。要一并停用两者，可先 `set_rotation(None)?` 再卸图。
- **适配范围**只检查从初态可达的动作。自动图遇到裁切或遮挡时，仅对关联区域或挂点最多减半三次，仍冲突则保留原位。无可动分支时返回错误。显式图原样检查，失败保留原播放。中途改向继承当前速度，按实际曲线和自转相位复检。路径至少分 24 段，自转加密采样最多取一周期的采样数，偏航步长至多 1°。采样间仍可能有短暂冲突。

### 展开与收束实验

原生示例 `unfold` 读取两份独立成品。先烘焙图集，在空的出样目录按同一原号取回七瓣绳结与七座冠环。

```sh
cargo run --locked -p bake
cargo build --locked --release -p native --bin native --example unfold
dir=target/glyphaera
echo '{"yaw_deg":[0,38]}' > "$dir/turn.json"
target/release/native "$dir" --samples 2078010 1 --planar 1344 960 --variant 2
target/release/native "$dir" --samples 2078010 1 --spatial "$dir/turn.json" --variant 2
p="$dir/samples/planar/2078010-2/planar.json"
s="$dir/samples/spatial/2078010-2"
show=apps/native/examples/unfold.json
target/release/examples/unfold "$p" "$s" "$show" 14 frames 2>target/poses.jsonl |
  ffmpeg -f rawvideo -pixel_format rgba -video_size 1344x960 -framerate 24 -i - -pix_fmt yuv420p target/unfold.mp4
```

- 最后两项为整秒时长和模式。`trace` 只输出逐帧记录，`frames` 同时向标准输出写每秒 24 帧的 RGBA，`live` 按实际经过时间采样，编码时须按记录中的 `t` 定时。三者均用原生渲染器准备图层。记录在标准错误流中，含展开量 `u`、偏航角、图层与座位、三维位姿及以左上角为原点的归一化屏幕位置。
- 改示例里的 `after_ms` 可复验中途改向。每段用时两秒。`space` 和 `side` 对应空间请求的首末角，`print` 回到原图。示例在 11.5 秒处改向，继承当时的速度。每次改向先沿实际曲线分 48 步检查空间连接、遮挡和相交，失败保留原动作。离散检查不能排除步间冲突。
- 实验只配对居中、1344×960、单层级的平面区域与基环直挂座。中心对极点，其余在基环局部坐标内取方向最接近的区域。对应必须一一成立。数量不符、嵌套、方向重合或路径冲突会报告失败。可在模式后追加 JSON 文件，按 `formation.json` 的 `children` 顺序给出图层地址。例如 `2092402/3` 的螺线需指定 `["eye","0","1","2","3","4","5","6"]`。
- 平面轮廓随基环，交织缺口保留在原笔画上。两端各自拟合的 `rise` 姿态提供盘心路径的两个控制点。区域脱离原轮廓，纹样随盘移动并向盘心收拢，接梁按运动中的盘缘重算。经圈、接梁和子阵取自空间档。返回依赖原始图层和对应关系，单靠空间档无法推回交织和留白。此实验不参与任一维度的选号或存档。

### 独立静态法阵

烘焙并构建原生程序后，以下命令在空目录中生成 30 号，保存后重新装包出图。批量复跑可将 `30 1` 换成 `0 100`。静态与四态请使用不同的输出目录。

```sh
mkdir -p target/static
cp target/glyphaera/atlas.* target/static/
target/debug/native target/static --samples 30 1 --static
for n in 1 2 3; do
  target/debug/native target/static --samples 30 1 --static --variant "$n" --diagnostics
done
dir=target/static/samples/30
cp target/static/atlas.* "$dir/"
target/debug/native "$dir" --export
target/debug/native "$dir"
```

游戏端将 `draw::sample_for(30, draw::Playback::Static)?.config` 保存为 `formation.json`。用 `draw::Pack::with_formation` 载入图集和配置，`draw::Scene::from_formation(&pack.formation)` 直接给出场景，照常把 `scene.pose()` 交给渲染器。根配置的 `"playback": "static"` 固定整棵构型的时钟、视角和光效，推进时间和改选都保持该帧。省略时沿用四态。

- 批量目录含成品 `static.png`、去饰 `wire.png`、配置和筛选记录。修改环径、路径角度或切圆等单值后，`--export` 重绘一张 `static.png`。官网发布仍使用四态包。
- 固定 1344 × 960、2.75 秒，按实际盘位、桥路和子盘投影检查画边与中心保护区。静态不加翻折抬升，不为自转预留整圈空间。盘群的可选细节在局部投影半径低于 48 px 时简化为单印。缩小窗口仍会按实际像素省略细节。
- 30 号静态候选 1、2、3 可分别从 `samples/30-1`、`30-2`、`30-3` 取回。默认静态取 1，四态取 2。26 号静态前三项 0、1、3 同为 70 分，默认取 3。单取 30/2 可观察简化差异，静态主盘内的次盘半径 52.01 px，四态盈帧仅 37.89 px，改配单印。

### 分舱和共弧逐层构图

烘焙后只给种子和静态用途就能出样。15 号在北舱排弧，南舱继续分舱。320 号在弧首和弧尾各挂双舱，中继放刻度盘。2078006 号在两翼盘群的 `node0` 布弧，中继继续分舱。比较各目录的 `wire.png` 和 `static.png`，可区分空盘与待装配的盘位。

```sh
for seed in 15 320 2078006; do
  target/debug/native target/glyphaera --samples "$seed" 1 --static
done
```

自动生成从定帧半高开始估算空间。每层乘以舱内切圆半径或弧上可挂子阵的半径，得到该处的半径预算。用父层构图字节和挂点名派生独立随机流，预算越紧越容易停止。小于 48 px 时可留空、交给装配或在盘面继续刻纹。其余自由挂点可选绘图、分舱、共弧、旋转对称、环带或混合分区，分舱内还可继承舱壁。

定帧实测投影半径不足 48 px 时，先沿挂点路径从内向外调整未指定的几何参数。继承舱将缺口传回提供顶点的分舱，按所需内切圆反推对应顶点。自动分区可扩张本席相邻的两个外沿顶点，反演带可在内孔约束内增大反演半径。共弧按挂点间距调整扫角，保留轨道半径、邻盘半距和父盘边界限制。挂点半径达到上限后，圆心仍能沿弧移动。在允许的扫角范围内，选择让同弧上最小投影尽量大的角度。每次调整后按原机位重测，其他挂点不重新抽取。

定帧通过后，分层构图还按 38° 侧视为挂盘内的子阵预留自转空间。逐层取偏心盘转到远端的投影，沿不足的路径试调可用的舱顶和扫角。试调必须保住定帧、其他深层挂点的投影余量和两机位的几何净空。达到边界或试调失败时保留上次可用的构图，`adjustments` 记录路径、像素和原因。侧视预留不撤席、不增加候选次数。平行挂盘适用远端估计，多层叠加可能偏保守，异面自转仍需实测。

```sh
target/debug/native target/glyphaera --samples 61 1 --static --variant 0
target/debug/native target/glyphaera --samples 10073 1 --static --variant 0
target/debug/native target/glyphaera --samples 542272 1 --static --variant 0
```

- 61 号变体 0 的 `north/north` 共弧从 47.55 px 增到 49.02 px。只改内层舱顶，南舱共弧不动。
- 10073 号变体 0 的 `start/end` 试调后仍放不下，自动退为空盘。用 `--composition` 将该处指定为 `"insert"` 时会拒绝，写明挂点和实测半径。输入里的 `tip`、`sweep` 始终锁定。
- 542272 号变体 0 的 `south/start` 挂点半径不变，南舱扫角从 236.6° 调到约 285.15°，投影半径从 47.8986 px 增至 48.0219 px。

如需指定关系，固定 15 号、变体 0 和同一图集，在两个空目录生成对照。比较两边 `samples/15-0/wire.png`。第一张从外墙和共用弦开始，两个三角舱的尖端留空，连线收在北舱内。第二张的连线是整阵的开弧，分舱跟着弧首的切线转向，弧心与缺口留空。

```sh
printf '%s\n' '{"split":{"north":{"rail":{}}}}' > target/cells.json
printf '%s\n' '{"rail":{"start":{"split":{}}}}' > target/arc.json
for name in cells arc; do
  mkdir -p target/"$name"
  cp target/glyphaera/atlas.json target/glyphaera/atlas.png target/"$name"/
  target/debug/native target/"$name" --samples 15 1 --static --composition target/"$name".json --variant 0
done
```

`--composition FILE` 只用于静态生成，可覆盖任一种子的默认起点。每层沿用父挂点的单位圆。省略几何参数时，由种子、变体与挂点路径给出。改一侧的参数不会推进另一侧的随机序列。子阵可继续填分舱或共弧，也可停止。

- 省略子阵或填 `null` 保留原装配规则，盘位够大就加印。`"blank"` 保留空盘，成品中以 `"seal": null` 明确留空，仅可用于子位。
- `"local"` 按本挂点的随机流取已有盘群绘图。`"insert"` 沿用父层选定的刻度盘或单带，适合重复同一图案。旧版 15 号变体 0 的双核可用 `{"split":{"north":"insert","south":"insert"}}` 复建。

| 层 | 构建次序与可改参数 |
| --- | --- |
| `split` | 在弦坐标系确定两端 (−1, 0)、(1, 0) 和上下顶点，按三边长求各自内切圆，沿内心到顶点的方向布置 `north`、`south`。可用 `tip: [x, y]` 改上顶点，要求 y > 0 且 x² + y² ≤ 1。下顶点 `bottom: [x, y]` 要求 y < 0 且 x² + y² ≤ 1。显式方案中省略下顶点则固定为种子原值。 |
| `rail` | 先留开口，再在带符号的 `sweep` 角度上等距取四个中心，角度绝对值大于 0 且小于 360°。依次是 `start`、游标 `traveller`、`relay` 和 `end`，除游标都可挂子阵。挂点半径受父盘余量和最近邻距离的一半限制，弧首尾也互相让位。 |

自动或指定的逐层构图都额外导出 `composition.json`，保留最终选择和调过的参数。配合 `quality.json` 的 `seed` 和 `candidate` 可在同版重建。发生调整时，`quality.json` 的 `adjustments` 记录该候选各次试调或回退，`attempts` 只计候选数。编辑时固定原候选号，避免自动筛选换到其他候选。成品仍须通过 `cell`、`on_arc` 和投影检查。原先被拒的变体可能进入默认候选池，跨版保留结果请直接加载 `formation.json`。旧档不需要构图输入。

```rust
let plan: draw::Composition = serde_json::from_slice(&input)?;
let sample = plan.select(15, Some(0))?.winner;
let formation = draw::Formation::parse(&sample.config)?;
let scene = draw::Scene::from_formation(&formation);
```

需要运行中改构图时，用 `Scene::editable(seed, index, &plan)?` 打开指定变体，向 `scene.edit(&next)?` 提交新构图。预生成仍走 `plan.select`。两者共用分区、定形和装配规则。可编辑场景按路径缓存局部挂位、图形和装饰预留，`scene.editor().unwrap().visits()` 按实际构建顺序列出上次成功提交的重算路径，包含整阵规划和试调各轮。旧式 `cluster` 每轮重建根与全部直属挂盘。根布局、全局选材、序列化、Rig 和运动校验仍整阵执行。

- `split` 可选 `chord_deg` 绕盘心旋转共享弦，`links` 可连接两舱。Rust 直接构造 `Composition::Split` 时补 `chord_deg: None, links: Vec::new()`。改北顶只影响北舱及读取该顶点的继承舱、桥端等依赖，转弦影响两舱。旧 JSON 省略这两项沿用原布局。
- 保留的直属挂点按 ID 继承自转角色、时钟和形态运动进度，按新几何重绑定轴线。新席从自转零相位加入，不继承已拆除席位的动作。手改墙和挂位可改变空间位置。新构型或运动预检失败时，原构型和在途动作都继续有效。同版重放保存种子、原号、初始构图、自转与形态、逐次编辑输入、事件和时间步长。单独导出 `editor.sample().config` 只保存定形结果。
- 原生窗口按 E 重读同一输入文件，终端输出重算路径或失败原因。可在自转文件前加 `--auto apps/native/examples/cast.json`，用 C、R 在途中操作。下例运行时将 `tip` 改为 `[0.36,0.85]` 后按 E。

```sh
printf '%s\n' '{"split":{"tip":[-0.46,0.85],"north":{"rail":{}},"south":{"rail":{"sweep":-245}}}}' > target/edit.json
target/debug/native target/glyphaera --edit 15 target/edit.json apps/native/examples/spin.json --variant 0
```

### 跨尺度分舱与选择性展开

在 `split` 或 `inherit` 的子位填 `{"inherit":{}}`，就把直接母层弦坐标系里的**两个顶点**带入本席。以本席内心为原点，内切圆半径为缩放比，从内心指向舱顶的方向为新弦的正向。每层继续用这两组相似变换重建墙、内切圆和 `cell` 关系。每座子阵都有自己的挂点和实例，继续填 `north` 或 `south` 才再迭代一层。换成 `split` 从该席重新取顶点，换成 `rail` 则改走共弧。根层、共弧和扇区不能直接使用 `inherit`。

静态变体首字节在 `0x40..=0x47` 时，由变体决定两侧都迭代两次，或让其中一侧只迭代一次、独立选材或留空。三角舱内切圆半径最多是母盘的 √2 − 1 倍，按 480 px 半高预算，第三次迭代最多约 34 px。前两次仍按实际投影检查。自动出样空间不足时在 `quality.json` 记录回退。指定树优先调未锁定的边界，仍放不下就报错。继承会跟随母层几何变化，独立分支只跟随自己的挂点。此分组旧种子重抽会改变挂点，旧成品直接加载 `formation.json`，四态不变。

从仓库根目录复跑。46/0 的 `south/south` 沿用两次下顶点，自动调节后从 46.65 px 增至 49.38 px。固定 46/0 后只换南舱，比较两份 `wire.png`、`static.png` 和 `formations.north`。

```sh
target/debug/native target/glyphaera --samples 46 1 --static

mkdir -p target/selective
cp target/glyphaera/atlas.* target/selective/
node -e '
  const plan = require("./target/glyphaera/samples/46/composition.json")
  plan.split.south = {rail:{sweep:241}}
  console.log(JSON.stringify(plan))' > target/selective/input.json
target/debug/native target/selective --samples 46 1 --static --composition target/selective/input.json --variant 0
```

### 在同一环带内填圆或铺砌

静态变体首字节为 `0x68..=0x6f` 时，变体选取 6–9 个等角扇区、各外沿顶点、孔径和一个开口。环带可共用选材或在自由席继续构图，投影不足 48 px 时先试调自动边界，仍不足才逐席退空。该组旧种子重抽会改变构图，旧成品可继续载入 `formation.json`。四态不变。

显式 `band` 的 `rim` 与 `seats` 等长（3–12）。从本层轴向逆时针编号，外沿第 i 点半径为 `rim[i]`，内沿是同向正多边形，顶点半径为 `hole`。要求 0 < hole < rim[i] ≤ 1，内三角形的两倍面积需大于 0.00001。第 i 区位于顶点 i 和下一点之间，末区接回 0。整区填 `null` 时只留孔边，省去该段外沿和两个盘。填一对 `[外席, 内席]` 时分别挂在 `2i`、`2i+1`，可各自指定子阵。席内的 `null` 允许装配，`"blank"` 则保留无印的盘。

- `tiled: false` 沿角平分线从外壁向孔洞放一大一小两个相切盘。令 s 为半个扇区角的正弦，半径比取 (1−s)/(1+s)，按两侧射线和孔边中较紧的一项缩放。大盘切外沿，小盘在侧边先限宽时可与孔边留缝。相切由构图生成，不增加桥或运动约束。
- `tiled: true` 从本区外沿起点向下一个内沿顶点引对角线，两座三角舱各取内切圆。邻舱的 `cell` 引用同一条墙。重算请编辑构图输入，成品的 `cell` 只检查包含，`cell_tip` 仍只适用于以直径为底的舱。

以下用 218/2 的相同七座子阵比较两种分配。另将 `rim[0]` 从 0.909 改为 0.71 复跑，只有第 7、0 区受影响。第 6 区始终敞开。

```sh
cat >target/band.json <<'JSON'
{"band":{"hole":0.235,"tiled":false,"rim":[0.909,0.987,0.862,0.876,0.954,0.758,0.792,0.969],"seats":[["insert",null],["insert",null],["insert",null],["insert",null],["insert",null],["insert",null],null,["insert",null]]}}
JSON
target/debug/native target/glyphaera --samples 218 1 --static --composition target/band.json --variant 2
mkdir -p target/tiled
cp target/glyphaera/atlas.* target/tiled/
node -e '
  const p = require("./target/glyphaera/samples/218-2/composition.json")
  p.band.tiled = true
  console.log(JSON.stringify(p))' > target/tiled/input.json
target/debug/native target/tiled --samples 218 1 --static --composition target/tiled/input.json --variant 2
```

### 局部反演环带

在任一层 `band` 中加 `"inversion":{"radius":0.42,"pole":[0.018,0.014]}`。极点默认在该挂盘的原点，半径与极点坐标均以挂盘为单位。沿用上一节的 `target/band.json`，取 218/2 的七对盘，将七个子阵从偶数席换到奇数席后再反演。把极点改成 [0,0] 看中心反演，此时去掉换席步骤可复现 0 号子阵缩至约 41.92 px 被拒。改成 [0.045,0.035] 看曲边越界。

```sh
dir=target/inversion
mkdir -p "$dir"
cp target/glyphaera/atlas.* "$dir/"
target/debug/native "$dir" --samples 218 1 --static --composition target/band.json --variant 2
node -e '
  const p = require("./target/inversion/samples/218-2/composition.json")
  for (const pair of p.band.seats) pair?.reverse()
  p.band.inversion = {radius:0.42,pole:[0.018,0.014]}
  console.log(JSON.stringify(p))' > "$dir/input.json"
mkdir "$dir/image"
cp "$dir"/atlas.* "$dir/image/"
target/debug/native "$dir/image" --samples 218 1 --static --composition "$dir/input.json" --variant 2
```

- 变换整条环带，原孔边成为外缘，原外缘围出新孔，开口仍无盘。反演盘缘得到新的圆心、半径和定向点，子阵按新挂位展开，内部图案保持自身构图。可将该环带放入混合分区的一席，其他分支不参与变换。
- 按旋转后的实际孔边逐条判界。令 n 为该边的单位外法线，a 为边上端点，极点 p 到该边的有向距离 d = (a − p)·n。每条边都要求 d > 0.00001，R > 0 且 0.00001 < R² ≤ (1 − |p|²)d/(1 + p·n)。这样单位圆外部的原像整个落在孔内，弧中段也受限。贴近孔边、尺度退化或越界时明确拒绝，包含保存为单精度后越界的路径和盘缘。显式指定的子阵仍须通过 48 px 检查。
- 穿过极点的支撑直线在有效线段上仍为直线，弧边复用三点弧采样为折线。相邻舱仍共用一条墙，曲边不写直三角舱的 `cell`。成品保存静态路径和挂位，编辑构图后重新生成才能重算相切和边界。直接编辑成品或驱动动作不会重算。
- 静态自动环带看本层 32 字节的末字节，最低位开启反演，次低位选择偏心。反演时优先在奇数席放置子阵。投影不足时先试调反演半径，记录在 `quality.json`。可单取 381/0 看四席保留。分舱和共弧等自动递进也可取到环带。四态不变。旧 JSON 缺省关闭，跨版重放用原 `formation.json` 和图集。Rust 直接构造 `Composition::Band` 需补 `inversion: None` 或给出 `Some(draw::Inversion { .. })`。

### 同阵分区混用盘桥、相切圆和镶嵌

`radial` 可以独立使用，也能放进分舱、共弧等已有挂位。`rim` 与 `hole` 沿用填圆与铺砌的环带边界。中心盘内切于孔边。每个 `sectors[i]` 独立选择关系，`null` 保留开口。下面固定 2072005/2，依次使用镜像双桥、共墙镶嵌、相切填圆、单桥和开口。

```sh
dir=target/radial
mkdir -p "$dir"
cp target/glyphaera/atlas.json target/glyphaera/atlas.png "$dir/"
cat > "$dir/input.json" <<'JSON'
{"radial":{"hole":0.22,"rim":[1,0.94,0.84,1,0.86],"sectors":[
  {"arm":{"mirror":true,"seat":{"imprint":{"sectors":5}}}},
  {"tile":["insert",null]}, {"pack":["insert",null]},
  {"arm":{"mirror":false,"seat":"insert"}}, null
]}}
JSON
target/debug/native "$dir" --samples 2072005 1 --static --composition "$dir/input.json" --variant 2
```

- `tile` 和 `pack` 仍用外、内两席。`arm` 只占外席 `2i`，沿指向外边中点的射线布盘。盘径受外边、两条侧边和中继空间共同限制，中继沿剩余间距居中。改 `rim[1]` 为 0.64，只有第 0 区的盘桥和第 1 区的分舱重排。再将首区 `mirror` 改为 `false`，只去掉 `right0` 和两条梁。每次用新目录复跑。
- 不传构图时，静态变体首字节在 `0xc0..=0xd7` 时从混合分区开始。分舱、共弧、盘群等的自由挂点也按局部取数选择混合分区。自动取 4–8 向，外席可呼应同一阶盘内印纹，其余按挂点和空间选材或停止。各区独立选取，允许重复。`mixed` 只标记根操作，嵌套结果看 `composition.json`。
- 用 `--samples 12 1 --static --variant 0` 看五向混合与桥端的共弧。18/0 同为五向，6 号席实投从 45.83 px 增至 79.96 px，8 号席也取得 64.90 px 的独立空间。216/0 在北舱继续分区。种子重算可能变化，旧版成品用原 `formation.json` 和配套图集重放。四态生成不变。

### 由装饰预留外弧

静态自由生成的根盘和局部挂盘都能先取纹样。沿用径向构图的字节段，`0xd8..=0xdf` 以第一段铭文、交织或星印的节距决定 3–8 个分区，再按各自剩余半径布盘。按本挂点首段纹样估算半宽，低于 8 px 时，`available` 排除 `frieze`。抽中该分支时退回 `mixed`，`adjustments` 记录路径、半宽和原因。可用默认样本 2089003/1 的 6 号挂盘复核。无指定输入时看 20、31、35 号的默认成品，分别由铭文、星印和交织起笔。单取 40/5 可看 4 号挂盘内的装饰带。候选准入、默认取样与四态不变。

显式输入可在 `radial.sectors` 的任意一席放 `frieze`。固定 15/0，分别把首区的 `ornament` 设为 `null`、`{"stars":3}` 和 `{"stars":40}`。每次换新目录，比较同机位的 `wire.png`、`static.png` 和 `quality.json`。

```sh
dir=target/frieze
mkdir -p "$dir"
cp target/glyphaera/atlas.json target/glyphaera/atlas.png "$dir/"
cat > "$dir/input.json" <<'JSON'
{"radial":{"hole":0.21,"rim":[1,0.98,0.97,0.94,1],"sectors":[
  {"frieze":{"ornament":{"stars":3},"seat":"insert"}},
  {"frieze":{"ornament":"script","seat":"blank"}}, null,
  {"frieze":{"ornament":{"braid":4},"seat":"insert"}}, {"pack":["insert",null]}
]}}
JSON
target/debug/native "$dir" --samples 15 1 --static --composition "$dir/input.json" --variant 0
```

- `frieze` 取两侧较短的外径，席号沿用 `2i`。省略 `ornament` 仅保留弧壁和挂盘。`seat: "blank"` 保留空盘，整个分区写 `null` 留开口。装饰带不参与跨缝填纹。
- `"script"` 按边刻字高、长刻线和端部留白预留弧带。`stars` 的枚数与 `braid` 的周期数取 1–255，沿弧等分，用半弦长的八成限制纹样半径。挂盘按两侧射线、内孔和弧壁各弦的净空内收，留出绕盘心翻转的空间。装饰带占用超过径深一半或估算半宽小于 8 px 时保留原弧，`adjustments` 记录挂盘路径、席号、申请量和原因。显式子阵仍受投影准入约束。
- 预留使用构图半径预算。成品沿用实际投影下的刻线、交织断口、星印和光点简化，受遮挡时仍可能隐去。改装饰后重新生成，运行时从 `formation.json` 重放已解出的弧、盘位和纹样。跨版本请保留该文件与配套图集。

### 用相邻盘沿构图

在静态 `radial` 或 `orbit` 内写 `"gaps": true`。普通混合分区和旋转对称的自动构图已开启，旧构图省略该字段时关闭。下面从六向混合阵取材，固定同一组接触测试顶点，分别关闭间隙构图、收缩上方顶点。各次输出使用独立目录。

```sh
dir=target/gaps
for name in auto full off short; do
  mkdir -p "$dir/$name"
  cp target/glyphaera/atlas.* "$dir/$name/"
done
target/debug/native "$dir/auto" --samples 2077001 1 --static --variant 0
node -e '
  const p = require("./target/gaps/auto/samples/2077001-0/composition.json")
  const save = name => require("node:fs").writeFileSync("target/gaps/"+name+"/input.json", JSON.stringify(p))
  p.radial.rim = [0.6528, 0.7776, 0.71360004, 0.8976, 0.62880003, 0.9408]
  save("full")
  p.radial.gaps = false
  save("off")
  p.radial.gaps = true
  p.radial.rim[1] = 0.45
  save("short")'
for name in full off short; do
  target/debug/native "$dir/$name" --samples 2077001 1 --static --composition "$dir/$name/input.json" --variant 0
done
```

- 对比 `wire.png` 和 `static.png`。`full` 样本在五处接缝形成十枚次级圆。两盘外公切线截出外角，碰到原有舱壁就沿用该壁。已有径向墙时，墙两侧分别取内切圆。没有墙时，内侧还能放一枚同时切两盘和共边的圆。若两盘半径为 a、b，切点相距 L，该圆半径为 L² / (4(√a + √b)²)。
- 切点朝外、顶点退到切线以内、空席相邻或小舱过窄时，接缝留空。内侧圆会避开孔边、中继和内盘，空间不足时只留外舱。缩短后剩四处接缝、八枚次级圆，远端四枚不变。另用 2078008/0 看留出整区的混合阵，2078014/0 看三向镜像。
- 新边和圆写入本层绘图，沿用印纹的投影分级，星线和圆沿分别在局部半径低于 8 px 和 3 px 时隐去。挂点、桥路和装配顺序不变。编辑 `composition.json` 后以同一变体重新生成。成品只存静态几何，直接编辑成品挂点或驱动动作不会重算接缝。跨版逐帧复现仍用 `formation.json` 和配套图集。

### 在同一骨架上换装

沿用「分舱和共弧逐层构图」中的 `cells`、`arc` 目录和保存的构图。每个新建的 `dress/` 目录都含两份可直接加载的静态配置与十张同机位图。每组图有正面和 `-side` 侧面（38°），包括共用去饰图 `wire`、两案成品和各自关泛光的 `-ink` 图。

```sh
cargo build --locked -p native --example motion
for name in cells arc; do
  target/debug/examples/motion target/"$name" --dress 15 0 target/"$name"/samples/15-0/composition.json
done
```

- 循线（`trace.json`）让同一枚印带着短铭文沿舱壁、弧外缘重复，弧末以盘印收尾。尖角向内退让，空舱盘留白。可用弧段变短时先收掉字带。
- 对印（`echo.json`）压低舱壁和弧线的亮度，用同一枚印呼应两舱或弧首尾。两案都不在游标、中继空盘和已有子阵的盘上加印。定帧时盘印投影半径不足 8 px 就留空。

`plan.select_with(15, Some(0), Some(draw::Emphasis::Trace))?` 可换成 `Emphasis::Echo`。省略指定方案时用原有的 `plan.select(15, Some(0))?`，由种子和变体决定。两案共用候选和图集，装饰不参与选案。成品保存实际盘印、槽缘用印（可选的 `drawing.edging`）和亮度，按原有的 `formation.json` 方式复用。旧档无此字段时沿用原貌。

### 沿实际外缘和星心装配

上面的 `target/inversion/input.json` 可直接交给换装示例。第一行用普通环带，第二行用偏心反演。输出在各自的 `dress/` 下。同一对盘在默认选案、指定循线与指定对印时共享挂位。另可单取静态 2079404/0 看自动反演循线，2080004/0 看螺旋盘群的叶盘。

```sh
cargo build --locked -p native --example motion
target/debug/examples/motion target/inversion --dress 218 2 target/inversion/samples/218-2/composition.json
target/debug/examples/motion target/inversion/image --dress 218 2 target/inversion/input.json
```

- `drawing.paths[].engrave` 标识可装配的外沿折线或星心。普通环带和混合分区的填圆、镶嵌取外边，反演后取原孔边的像。开口不标记。反演弧按弧线凸起的方向定外侧，强偏心时若端部射线之间净空不足，该段退去装饰，保留原弧。循线按实际弦长累计，每端留 18%，从余下各弦端点到单位圆和两侧射线的最小净空里分配字高、细边和长短刻线。投影字高降至 13 px 时仅剩细边，低于 2 px 时细边也退出。对印沿用可用空盘，跳过桥接点、子阵盘和显式 `blank`。
- 盘内小印和接缝星纹按星谷半径缩放中心印，方向取首个星尖。随投影缩小先收印、再随星纹一起收光。装配共用本阵的图集与净空淡出。独立子阵从 48 px 开始简化，侧视极小时可能只剩挂盘和桥。去饰、关光和缩小须分别观察。
- `drawing.edging` 启用全盘循线，覆盖舱壁、共弧和标有 `engrave` 的路径。装饰带可在折线或星心上指定 `paths[].seal`，仅该路径优先用这枚印。对印时为局部铭文或星印留位，不会开启其他分区的循线。
- 旧 JSON 缺省 `engrave: false`，未指定局部印时沿用原绘制规则。Rust 直接构造 `rig::Path` 时可填 `seal: None`。新种子存档需配套新版绘制端，跨版复看仍用原存档。边界随构图重算，绘制时按当前机位和分辨率取舍细节。诊断墨量未计入新增外沿和星心装饰。

### 单形态持续自转

静态包可单独挂载 `draw::Rotation`。运动种子只决定周期和方向，不参与构图筛选。第一直属盘带动整组子阵，其他直属盘共用另一档速度。盘心、相机、桥端和局部构型保持原值。

```rust
let mut scene = draw::Scene::from_formation(&pack.formation);
let mut motion = draw::Rotation::from_seed(42);
scene.set_rotation(Some(motion))?;
scene.advance(2.0); // 游戏每帧传入增量秒数，渲染 scene.pose()
motion.others = 0;
scene.set_rotation(Some(motion))?; // 成功替换时从原定帧重新计时
scene.set_rotation(None)?; // 立即回到静态
```

独立保存运动 JSON 和启用后的累计秒数即可从同一构图复现。旧四态包拒绝挂载。编辑 [rotation.json](apps/native/examples/rotation.json) 中两组参数，`period` 为周期秒数，`primary` 和 `others` 为每周期有符号整圈数（i8），零为静止。烘焙后运行以下命令，左至右为静态、只转主盘、主盘反转且其余盘双速正转。每栏以 1344 × 960 渲染，视频原速 6 秒。

```sh
cargo run --locked -p native --example rotation -- target/glyphaera 30 apps/native/examples/rotation.json | ffmpeg -f rawvideo -pix_fmt rgba -s 4032x960 -r 24 -i - -vf scale=2688:640 -pix_fmt yuv420p target/rotation.mp4
```

安装时按最快盘每 3° 采样一周期，在定帧尺寸复查画边、盘心遮挡、桥路和各层 48 px 细节门槛。采样不能排除两点之间的短暂冲突。静态 54 号候选 2 的主盘正转一圈、其余反转两圈时，桥路穿入旋转子盘的中心保护区。调用返回错误，旧运动和时钟继续，游戏可自行换参数或停用，构图不会重抽。

### 自定义形态与途中改向

`--forms` 和 `--show` 同时收到数字与形态文件时调用 `forms.select(seed, spin, variant)`。在静态流上按默认机位验证形态绑定、可达姿态、声明的边和可选自转。起点、其他可达稳态及启用自转时起点的四分之一周期样本还要转到正视，逐一复查层序、画边、盘心、桥路和细节。失败时记录原因，默认取样继续从原流补位。静态入口不检查未用的动作。

下例中 30 号的 2、23、24 均相容，默认取 2。12 号候选 19 在默认机位通过，正视 fan 遮挡盘心。42 号候选 0 在 fan → lean 第 15/24 处遮挡盘心。播放器按场景机位复查实际路径。生成阶段不预测 `Show` 事件、计时或途中改向，也不保证正视下每个途中帧都通过。

如需固定变体，在命令末尾追加 `--variant 23`。游戏可将 `forms.select(30, spin, Some(23))?.winner.config` 保存为 JSON。传入文件路径时直接挂载该构型，保留场景机位的验证，不再筛选，不能同时指定变体。

先烘焙图集。按 **← / →** 浏览可达名称，按 **Enter** 直接选定。窗口标题显示所选目标或拒绝原因。把 `five.json` 换成 `one.json` 或 `two.json` 可试单态和双向切换。省略 `spin.json` 即停用持续自转。

```sh
ex=apps/native/examples
cargo run --locked -p native -- target/glyphaera --forms 30 "$ex/five.json" "$ex/spin.json"
```

[五态配置](apps/native/examples/five.json) 的 `initial` 指定起点，`seconds` 是每次过渡的秒数。`forms` 以形态名为键。普通位移用相对静态构图的 `offsets`，按直属子阵 ID 覆盖 `[x, y, z, fold_deg]`。位移以父盘半径为单位，附加角绕原铰轴翻折，未写的盘沿用静态姿态。`to` 列出单向出边，互相列出即可逆，省略表示无出边。添加形态只需增加一个条目和指向它的边。

- `redirect: "target"` 按当前目标判定。由 rest 前往 rise 途中可选 fan，不能选 lean。
- `redirect: "settled"` 按上次抵达的形态判定。同一时刻可选 lean，不能选 fan。途中返回 rest 需要 rise 声明返回边。
- 改向继承当前位姿与速度，重复目标不延长过渡。拒绝切换或替换时旧轨迹和运动时钟继续。游戏可用 `form_names()`、`form_target()` 查询名称和当前目标。

```rust
let mut scene = draw::Scene::from_formation(&pack.formation);
scene.set_forms(serde_json::from_slice(&forms_json)?)?;
scene.set_rotation(Some(serde_json::from_slice(&spin_json)?))?;
scene.select_form("rise")?;
scene.advance(0.75);
scene.select_form("fan")?;
scene.set_rotation(None)?; // 形态过渡继续
```

安装时从起点遍历可达姿态和声明的边。选取目标时用当时的速度和自转进度重查实际路径。检查沿用画边、盘心、桥路与 48 px 细节门槛，装饰随挂点继续按净空淡出。稳态自转按最快盘每 3° 采样，过渡至少分 24 段，按转速加密到最多一周期的采样数。离散采样可能漏掉短暂冲突，尤其在一次过渡跨多个周期时。静态 30 号候选 2 的 lean 形态中，node0 改成 `[0, 0, 0.12, 28]` 后单独切换可用，叠加示例自转会触发细节门槛。

[原速录制](apps/native/examples/forms.rs) 以固定时钟渲染 6 秒，0.50 秒选 rise，1.25 秒改向 fan，3.25 秒选 lean。

```sh
cargo run --locked -p native --example forms | ffmpeg -f rawvideo -pix_fmt rgba -s 1344x960 -r 24 -i - -pix_fmt yuv420p target/forms.mp4
```

### 由游戏时钟和事件驱动演出

五态示例把主盘在所有形态的 Z 偏移统一增加 0.32，保持相对行程和改向速度。以下间隙推导使用旧版静态 31 号候选 1。候选 1 的主盘与下方子盘可以在画面中重叠。两盘都绕 X 翻折，沿 Z 的半跨度是 `半径 × |sin(折角)|`。展开到 fan 时，盘心高差 0.32，减去两盘半跨度 `0.43 sin(18°) + 0.26 sin(25°)` 后还余约 0.0772 个底盘半径。

如何验证提前释放时的帧间间隙？设蓄力进度为 `u ∈ [0, 1]`，以 rest 为 0、rise 为 1。按 [Track::towards](crates/rig/src/lib.rs)，释放时位置为 `q = 3u² − 2u³`，速度乘以过渡时长为 `6u(1 − u)`。改向 fan 的时长相同，三次贝塞尔曲线前两个控制点分别位于 `q` 和 `q + 2u(1 − u) = 2u + u² − 2u³`，末两个均为 fan。实录在 `u = 0.5` 释放，第二控制点恰在 rise。若 `0.5 < u < 1`，该控制点会越过 rise，在 `u = (1 + √13)/6 ≈ 0.768` 时达到最远的 1.219855 倍行程（主盘 Z 偏移约 0.540，折角约 −26.84°）。

两盘的保守间隙为 `z₀ − z₁ − 0.43|θ₀| − 0.26|θ₁|`，折角用弧度。由三角不等式，混合姿态的保守间隙至少等于各姿态间隙的同权凸组合。上述四个控制点都在 rest、最远控制点和 fan 的凸包内，三个顶点的保守间隙分别约为 0.320、0.338 和 0.0714，因此任意蓄力进度释放都能保持正间隙。蓄力和从静止的 fan 回落到 lean（间隙约 0.306）只需检查两端，因为起止速度均为零。这一结论仅覆盖该施法路径和这对圆盘，其他途中改向要重算控制点。

在同一份五态构图上换演出，再保持施法演出不变，换到种子 31。先按上文烘焙，逐条运行，Esc 退出。

```sh
ex=apps/native/examples
cargo run --locked -p native -- target/glyphaera --show 30 "$ex/five.json" "$ex/ward.json" "$ex/spin.json"
cargo run --locked -p native -- target/glyphaera --show 30 "$ex/five.json" "$ex/cast.json" "$ex/spin.json"
cargo run --locked -p native -- target/glyphaera --show 31 "$ex/five.json" "$ex/cast.json" "$ex/spin.json"
```

- [结界](apps/native/examples/ward.json) 每 2 秒交替选择 rise 和 rest，循环播放。即使省略末尾的自转文件，计时仍有效。
- [施法](apps/native/examples/cast.json) 按 C 蓄力，等多久都只会停在 rise 自转。按 R 释放，选中 fan 后 2 秒转向 lean。蓄力不足 1.5 秒时释放可观察途中改向。提前按 R 或长按重复输入不会预订下一次释放。
- 窗口标题显示当前目标和下一目标。`--show` 需要形态图。只看静态成品用 `--forms 30 --none`，末尾加 `"$ex/spin.json"` 可单独自转。数字种子按静态流选号，也可直接传静态构型文件。

游戏拿到上节挂好形态的场景后，用一个播放器推进时钟。每次传入距上次调用的时间和区间末尾的可选事件，同一时刻的后续事件传零时长。事件名由宿主约定，示例窗口把 C、R 分别映射到 charge、release。

```rust
let mut show: draw::Show = serde_json::from_slice(&show_json)?;
show.tick(&mut scene, Duration::from_millis(500), Some("charge"))?;
show.tick(&mut scene, Duration::from_millis(750), Some("release"))?;
show.tick(&mut scene, Duration::from_secs(2), None)?;
```

`tick` 已推进场景，每帧只调用一次时钟推进逻辑。返回值表示有无触发。按序执行 `cues`，每项等待正整数毫秒 `after_ms` 或一个匹配的 `event`。从启动或上次选中目标起算，跨帧补齐到期项，同刻先处理计时。每个输入最多消费一次。末项后由 `repeat` 决定是否重来，默认结束。等待、结束和拒绝后仍可调用 `tick` 继续已有运动。形态文件决定姿态和合法路径。触发时若选取失败，返回步骤和原因，停止后续指令，保留原轨迹。例如将结界挂到 one.json，2 秒时会拒绝 still 到 rise。

[固定时钟回放](apps/native/examples/show.rs) 在 0.25 秒先释放、0.50 秒蓄力、1.25 秒再次释放。结界忽略这三个事件。替换种子或演出文件即可复录。

```sh
cargo run --locked -p native --example show -- 30 apps/native/examples/cast.json | ffmpeg -f rawvideo -pix_fmt rgba -s 1344x960 -r 24 -i - -pix_fmt yuv420p -preset veryfast -crf 17 target/cast.mp4
```

### 从静态成品推导演出

把形态文件换成 `--auto`。下例用相同的 C 蓄力、R 提前释放和两秒后回落。12/0 有共墙、相切和单双桥，1/1 有沿弧游标，15/0 可看舱顶联动。首个命令可独立出静态成品。数字入口允许同号调整挂位，指定成品文件时固定原构图。录制时将最后一项换为 0 可取正视。

```sh
ex=apps/native/examples
target/debug/native target/glyphaera --samples 12 1 --static --variant 0
file=target/glyphaera/samples/12-0/formation.json
target/debug/native target/glyphaera --show 12 --auto "$ex/cast.json" "$ex/spin.json" --variant 0
target/debug/native target/glyphaera --show "$file" --auto "$ex/cast.json" "$ex/spin.json"
target/debug/examples/show "$file" "$ex/cast.json" --auto 38 | ffmpeg -f rawvideo -pix_fmt rgba -s 1344x960 -r 24 -i - -pix_fmt yuv420p target/side.mp4
```

`draw::Forms::cast(&formation)?` 只读取已定稿的挂点、关系和实际位姿，生成 rest → rise → fan → lean。事件名、提前释放时机、回落等待与自转仍由宿主选择。可直接用 `serde_json::to_vec(&forms)?` 存成形态文件，编辑后照旧挂载。跨版复现请同时保存成品、图集、动作、事件时刻和自转。运行中用 `scene.set_forms(forms)?` 替换。要回到静止原图，停送事件后依次调用 `scene.set_rotation(None)?` 和 `scene.clear_forms()?`。

- 只驱动首环无公转的直属挂点。盘内图形和子阵随挂盘，声明前后遮挡的一对盘保持原位。携阵盘用 38° 侧视下同半径远端的投影余量分配折角，超过 48 px 的部分每像素一度，限制在 1–22°。其他席取 34°。这是初始幅度，细节显示仍按实际机位判断。
- 若挂盘内还携带子阵，自动施法对该分支的蓄力和释放分别求解。按场景、正面、38° 机位复算从静止到目标的中点和端点。投影或净空不足时，直径舱优先扩大内切圆，按两段时长给提前释放的继承速度留出行程。仍放不下再单独缩减该方向的折角，可单向停在原位。已有侧视不足的挂点按各自静止时的远端投影约束，原有场景预检和绘制门槛不变。这一步只在生成动作时执行，不能保证任意自转相位、途中改向和跨层遮挡都安全。
- 共弧按弧上位置依次到位，点状游标沿弧往返。直径舱联动舱顶与内切盘。固定舱壁从外向内翻折，普通盘从内向外，静态相切的内盘反折。接触不算桥。出桥席提前，单路末端反折，多路汇合延后。不能原地切向翻折的连桥席尝试沿父盘法线升降。
- 每个目标可选 `arrive`，按席名给出从选中到停稳的秒数，须为正且不超过 `seconds`，省略沿用整段时长。到位后保持零速，整段抵达仍按 `seconds` 判定。自动蓄力在 0.8–1.5 秒间分批到位，释放倒序，回落共用 1.5 秒。改向从各席当前速度接续。开弧和舱高按各席时长查反转极值，其余几何仍按整段采样，不能保证任意两帧之间都安全。
- 数字种子配 `--auto` 先按静态规则确定原号，调用 `Source::cast` 在该号上为绳结、空环预留挂点，或将盘群的升降、折转和侧视投影反馈给可调挂位与弧段。显式盘位保持锁定。场景挂动作时再预检实际轨迹。无可动席或预检失败会报错，不换种、不换变体。挂载失败保留原场景。手配形态文件走原有筛选流程。旧版 2072005/2 已与当前反演构图不同，同盘对照须载入原档。

预生成同一份施法成品用 `--static --cast`，输出位于 `samples/cast`。省略原号时沿用静态默认编号。`Source::select_cast` 和批量导出保留静态选号的尝试顺序，仅以同号施法结果更新选中项。指定原号只记一次尝试。预生成校验形态，宿主追加自转或输入时仍须检查返回值。下例预生成与运行时分别以文件和数字加载同一变体。使用空的目标样本目录。

```sh
ex=apps/native/examples
target/debug/native target/glyphaera --samples 2092400 1 --static --cast --variant 47 --diagnostics
d=target/glyphaera/samples/cast/2092400-47
target/debug/native target/glyphaera --show "$d/formation.json" "$d/forms.json" "$ex/cast.json" "$ex/spin.json"
target/debug/native target/glyphaera --show 2092400 --auto "$ex/cast.json" "$ex/spin.json" --variant 47
```

### 共弧与分舱共用施法事件

沿用上面的 C 蓄力、R 释放、两秒后回落。两个形态文件都能直接接收保存的 `formation.json`。数字入口按动作和自转筛选种子的静态变体。要复核某一件成品，把数字换成该文件路径，挂载失败时不会改选构图。

```sh
ex=apps/native/examples
cargo run --locked -p native -- target/glyphaera --show 1 "$ex/glide.json" "$ex/cast.json" "$ex/spin.json"
cargo run --locked -p native -- target/glyphaera --show 15 "$ex/fold.json" "$ex/cast.json" "$ex/spin.json"
# 固定时钟，末位为偏航角。改成 0 录正视。
cargo run --locked -p native --example show -- 15 "$ex/cast.json" "$ex/fold.json" 38 | ffmpeg -f rawvideo -pix_fmt rgba -s 1344x960 -r 24 -i - -pix_fmt yuv420p target/fold-side.mp4
```

- [共弧](apps/native/examples/glide.json) 的 `along_arc` 写 `[行程, 折角]`。行程从盘心原位起算，乘以 `on_arc` 带符号的整段扫角。蓄力时小印沿弧后退，释放后继承速度再反向，盘面绕当地切线翻折。
- [分舱](apps/native/examples/fold.json) 的 `cell_tip` 写 `[x, y, 折角]`。以 `cell` 前两条相邻舱壁的外端为直径，从 −X 到 +X，在上半单位圆内给出新顶点，要求 y 为正。对侧舱的坐标随直径反转。每帧用新舱壁求内切盘，带动盘上构件绕平行于直径的轴翻折。

折角用度。两种动作只挂首环直属、无公转的对应结构，同一挂点在可达形态间只用一种动作。改向时额外检查开弧行程和舱高的曲线极值，防止越过缺口或翻过共弦。遮挡、穿插与细节仍按上文采样。普通位移走弦或越壁会被拒绝。没有直属盘的单带可保留静态或单态时钟，无法挂载需要 `node0`、`node1` 的五态。

### 固定盘心的切向翻折

`tangent_fold` 按直属席号给出折角（度）。轴穿过盘心，垂直于首环中心指向盘心的半径。相同折角会随席位旋转，镜像梁仍接在实际盘缘。铺砌三角舱可以保持共墙，填圆可让内外盘反向翻折。相切本身不生成连接。要求原盘与首环共面、无公转、盘心不在圆心，同一席位不能混用位移或其他关节。

[七席示例](apps/native/examples/petals.json) 只指定动作。烘焙后单取 2072014 的变体 0，按 C 蓄力，0.75 秒后按 R。也可只用第一条命令导出静态阵。

```sh
ex=apps/native/examples
target/debug/native target/glyphaera --samples 2072014 1 --static --variant 0
target/debug/native target/glyphaera --show target/glyphaera/samples/2072014-0/formation.json "$ex/petals.json" "$ex/cast.json" "$ex/spin.json"
target/debug/native target/glyphaera --show 2072014 "$ex/petals.json" "$ex/cast.json" "$ex/spin.json" --variant 0
```

固定时钟回放中，七席取 ±30° 时，偏航 38° 有 12 帧子阵投影半径不足 48 px。示例改用 ±15°，正视和 38° 各 144 帧通过。侧视是额外复核机位，不参与种子选取。

### 弦曜 · 盘桥与套环

[构型](apps/native/examples/lyra.json)和[行程](apps/native/examples/pluck.json)共用下文的施法和自转配置。按 C 收弦，约 0.75 秒后按 R。金盘沿暗槽抬起，两侧金环翻开，弧肋从下方坠座撑住环缘。看金盘六点钟的亮扣，竖桥接到半径的 0.78 处。横梁在同一位置走盘后，在两孔内与更深处的蓝弧交叉。两者都应止于环壁。

```sh
cargo run --locked -p bake
ex=apps/native/examples
cargo run --locked -p native -- target/glyphaera --show "$ex/lyra.json" "$ex/pluck.json" "$ex/cast.json" "$ex/spin.json"
cargo run --locked -p native --example show -- "$ex/lyra.json" "$ex/cast.json" "$ex/pluck.json" 0 --ink | ffmpeg -f rawvideo -pix_fmt rgba -s 1344x960 -r 24 -i - -pix_fmt yuv420p target/lyra-ink.mp4
```

末行去掉 `--ink` 录成品，角度换成 52 看侧面。去饰同《星阙》。按 24 fps 从第 0 帧计，12 帧蓄力，30 帧提前释放，32 帧仍在收拢，66 帧展开，78 帧回落，114 帧归位。以下反例各自从原配置开始，在第 66 帧正面关泛光复看。

| 交界 | 单项对照 | 组合失效与修正 |
| --- | --- | --- |
| 桥端 | 把 `fan.offsets` 中 `key` 的 Z 偏移改为 −0.345，`sun` 的 Z 偏移改为 0，亮扣仍在 | 保持低坠座，只恢复金盘升程 0.202，桥头被盘面吞掉。坠座改回 0.108，接点随盘升起。 |
| 透孔 | 单把 `fan.offsets.left` 的 X 偏移改为 0.396，或单给底盘 `drawing.sockets` 加 `"left":3.6`，左孔仍见后弧 | 两项叠加，梁端的槽底挡住后弧，孔内仍见横梁。撤去梁端暗槽，梁端收回孔外。 |
| 主纹 | 分别将 `fan.offsets.west` 设为 `[0.572,-0.55,0.56,-39]` 和 `[-0.13,0.427,0.56,-39]`，金盘内的花瓣完整 | 合用前者横移与后者抬高，左环切断花瓣。恢复外展行程，让环冠离开主纹。 |

运行 `cargo test --locked -p native --test forms lyra`。梁轨只让同面和后方的铭文退让。检查前景字饰时，要整条移除横梁作对照，改成零宽单线仍会触发避让。对照主花时比较区域内的 RGB 差异，同色冠尖也可能盖住花瓣。

**帧间净空**按上文的单次改向公式计算。以底盘为局部坐标，取静止、1.22 倍蓄力偏移和展开三点，分别求最低盘心和最大绝对折角。横梁在 Z = 0.056，后弧在 −0.061。沿底盘法线，金盘和双环到横梁的间隙可分别按以下两式估算下界，单位与场景一致。

- `0.823 × (0.29 − 1.22 × 0.045 − 0.056 − 0.56 sin(14.1°)) > 0.0351`
- `0.823 × (0.39 − 1.22 × 0.018 − 0.056 − 0.308 sin(54.86°)) > 0.0495`

双环与金盘的横向中心距至少为 `1.03 − 1.22 × 0.064 > 0.308 + 0.56`，金盘与坠座的纵向中心距至少为 `0.31 + 0.784 − 1.22 × (0.096 + 0.061) > 0.56 + 0.197`。这些下界只覆盖本构型从静止起步、一次提前释放及停稳后回落的指定零厚度面和横梁。弧肋、局部饰件与其他改向需另查。

### 潮冠 · 镶嵌套环

[潮冠](apps/native/examples/coronet.json)把旋转的八瓣花嵌在冰蓝底盘上。按 C，花盘沿槽向内收，左右两枚金环下沉。约 0.75 秒后按 R，双环继承速度再翻起。看蓝色后弧从孔中露出、在金壁处中断。调[行程和折角](apps/native/examples/surge.json)时，花槽跟随挂盘。

```sh
cargo run --locked -p bake
ex=apps/native/examples
cargo run --locked -p native -- target/glyphaera --show "$ex/coronet.json" "$ex/surge.json" "$ex/cast.json" "$ex/spin.json"
cargo run --locked -p native --example show -- "$ex/coronet.json" "$ex/cast.json" "$ex/surge.json" 0 --ink | ffmpeg -f rawvideo -pix_fmt rgba -s 1344x960 -r 24 -i - -pix_fmt yuv420p target/coronet-ink.mp4
```

末行去掉 `--ink` 可录成品，偏航 0° 改为 55° 看侧视，78° 看近掠射。1.25 秒提前释放，2.75 秒展开，3.25 秒开始回落，4.75 秒归位。去饰方法同下节。

- `rings[].motif.drawing.sockets` 把挂盘名映射到大于 1 的槽半径倍率。例 `{"bloom":1.13}` 沿底盘法线投下花盘中心，在底盘上画出 1.13 倍花盘半径的暗槽，收住底纹和发光。装配字带按整字留边。槽底也会遮住更深的线条，透景孔不设槽底。
- `children[].face` 可写 `{"annulus":{"inner":0.704}}`，孔径占比须大于 0 且小于 1。内外缘之间遮挡后景。装配时沿每个字形的视线比较深度，只为前方或共面的环壁留边。静态构型的形态检查保留整环画边，允许投影重叠。直属环与实体盘或另一环按零厚度面检查，共面比较径向范围，异面从交线弦段扣除孔内区间。形态的 `front_of` 仅接受两个 `plate`，开弧和带孔环不能借实盘指定层序。
- 帧间下界沿用上文的 1.22 倍控制点。以底盘为局部坐标，取 rest、rest 加 1.22 倍 rise 偏移、fan 三点的 `0.894 × (z − r |θ|)` 最小值，θ 为相对底盘的弧度。花盘距底盘大于 0.0057，双环大于 0.0600。后弧在 −0.036654，离双环大于 0.0966。仅覆盖本构型静止起步、任意时刻单次释放、展开停稳再回落的这些盘面。其他路径的离散检查可能漏掉短暂相交，边饰和侧视可读性需另看。

运行 `cargo test --locked -p native --test forms coronet`。单独删掉 `sockets.bloom` 会露出底纹，将 `west.face` 改成 `"plate"` 会封孔。这两项以关泛光的原生回读检查。将形态 `rise` 换成 `{"offsets":{"west":[0,0,-0.49,-19]}}`，起止盘面分离，途中切入环壁，挂载时拒绝。

### 星阙 · 错层盘桥

烘焙后打开[星阙](apps/native/examples/zenith.json)，按 C 蓄力，约 0.75 秒后按 R。正上方的竖桥接到金盘的 0.78 倍半径处，横梁从盘后穿过。金盘抬升转正时，两侧弧肋撑开，露出下方的冷色字盘。用 [ascend.json](apps/native/examples/ascend.json) 调整翻折、升降和过渡时间。

```sh
ex=apps/native/examples
cargo run --locked -p native -- target/glyphaera --show "$ex/zenith.json" "$ex/ascend.json" "$ex/cast.json" "$ex/spin.json"
cargo run --locked -p native --example show -- "$ex/zenith.json" "$ex/cast.json" "$ex/ascend.json" 78 | ffmpeg -f rawvideo -pix_fmt rgba -s 1344x960 -r 24 -i - -pix_fmt yuv420p target/zenith-side.mp4
```

录正面把 78 改为 0。去饰时给各层的 `drawing` 打开 `wireframe`，移除各层 `style`，录制角度后加 `--ink`。保留同一份形态图、盘位和接点。

- `route.rib` 以两端盘缘的角度对 `from_deg`、`to_deg` 指定左右轨各自的接点。每对角度差的绝对值须在 0° 与 180° 之间，跨零可写成 `[-20, 15]`。两轨沿起端朝外的半径共同弯曲，`bow` 为中点弓高与两端弦心距离的比值。翻折带动接点，铭文自转不带动接点。装配时按轨间投影宽度淡入内拱与翼纹。
- `drawing.intensity` 调整该环墨色与发光强度，默认 1，遮罩保持原有不透明度。`children[].focus` 指定盘心光点最大半径占比，默认 0，随盘面法线接近构型 Z 轴而增强。两项范围均为 0 到 1。这里的轴线、开弧、花瓣、配色和起落节奏由配置指定。
- 帧间检查沿底弧法线，取底弧半径 0.96 为局部单位。沿用上文继承速度的 1.22 倍控制点上界，金盘和字盘的相对底弧折角绝对值分别至多 57°、6.1°，盘心高度差至少 0.57，字盘中心高度至少 0.18。两盘间隙至少为 `0.96 × (0.57 − 0.45 sin(57°) − 1.1 sin(6.1°)) > 0.0726`，字盘与底弧至少相隔 `0.96 × (0.18 − 1.1 sin(6.1°)) > 0.0605`。仅覆盖本构型静止起步、任意一次蓄力释放、展开停稳后的回落。此界只用于盘面，弧肋按 40 段采样，边饰、桥宽、极短冲突仍需复看。

### 暮衡 · 盘桥回归

烘焙图集后，`--forms` 和 `--show` 的种子位也可填静态构型路径。运行[暮衡](apps/native/examples/vesper.json)，按 C 蓄力，约 0.75 秒后按 R。右下双轨从主盘内圈接往锁盘，上方横梁从主盘背后经过。下列第二条命令按上述施法时钟录制正面，将最后的 0 换成 78 可录侧视，角度后加 `--ink` 可关闭光点与泛光。

```sh
ex=apps/native/examples
cargo run --locked -p native -- target/glyphaera --show "$ex/vesper.json" "$ex/lift.json" "$ex/cast.json" "$ex/spin.json"
cargo run --locked -p native --example show -- "$ex/vesper.json" "$ex/cast.json" "$ex/lift.json" 0 | ffmpeg -f rawvideo -pix_fmt rgba -s 1344x960 -r 24 -i - -pix_fmt yuv420p target/vesper.mp4
```

- `beam.rim` 仍接受布尔值。数组 `[0.78, 1]` 则声明必现直梁，两个数分别给出起止盘的接圈半径比，范围为 (0, 1]，不带分支。取指向对盘的向量在本盘面上的投影，沿该方向落点。形态检查拒绝失活、端点倒置和中点被直属实盘遮住的接梁，仍须检查字带、桥宽及接点附近。普通后梁用 `true`，允许中段被遮挡。
- [形态文件](apps/native/examples/lift.json) 的可选 `front_of` 只检查列出的直属实心圆盘对，前者在前。共面查圆内域，斜盘查两盘在公共交线上的弦段。分离后在投影连心线的重叠处比较射线深度。偏离连心线的狭窄重叠可能漏检。检查沿用形态播放器的离散采样及默认相机，录制角度只影响出图。
- 本例可另证帧间安全。按上文释放控制点上界 1.22，主盘与月盘的中心高度差在所有控制点都至少为 0.32，两盘折角绝对值分别不超过 19.52°、22°。因此沿 Z 的间隙至少为 `0.32 − 0.54 sin(19.52°) − 0.29 sin(22°) > 0.0309`。月盘与底弧至少相隔 `0.32 − 0.09 − 0.29 sin(22°) > 0.121`。适用于静止起步、任意一次蓄力释放和 fan 停稳后的回落。改构型、改铰轴或连续改向需重新计算。

### 构图与官网预设

在朔态平面上，生成器把直属盘和连桥在半径 0.70 以外占用的角度合并，用最长空段安排外缘。种子可选原骨架、变宽开弧或交角分舱。空段太窄时沿用原骨架。新轮廓共用首环的翻折平面，直属盘随折角抬升，让盘心保护区保持在框线前面。完成这些调整后再筛选。

- 开弧可看 26 号。编辑 `rings[0].motif.drawing.regions[0].cut`，切圆偏移的方向决定开口朝向。外半径为 1 时，弧腹最宽处为 1 加偏移长度再减切圆半径。生成时两端依空段收尖，弧腹随开口大小和背侧余量调整。
- 分舱可看四态 30 号候选 2、8 号候选 1。首环的 `paths[0]` 将一个顶点朝向空段，`paths[1]` 用割弦或另一多边形的边截出角腔。改割弦时调整 `shape.fold` 两端，改交框时调整 `angle_deg` 和 `scale`。只为朝向空段的角腔预留空间，其他角可以被盘或桥截断。

主盘可以独立选用双盘、螺旋三盘或单盘。组合盘用自己的挂点与桥路再算一次外缘。从四态候选流取 22 号的候选 13 看外层开弧和主盘割弦，取 28 号的候选 9 看外层割弦和主盘开弧。要单独换一个侧盘，可把 22 号的 `formations.node1` 复制到 28 号同名位置，保留 28 号的 `children` 和 `links`，重新加载。手工替换沿用保存的选材，不会自动重排印位。

新种子在根配置写入 `assembled: true`，整棵构型共用。旧配置省略时默认关闭。原生按 **D** 相对配置切换，`--ink` 始终按关闭、开启输出。装配关闭时仍有基本风格与印纹，纯几何请用 `sample.wire`。同号重新生成会改变局部构型，重放请直接读保存的 JSON。绘制源码参与 `releaseId`，升级时需重建同版定帧索引。

四态预设筛选通过后，以 1344 × 960 取四态和偏航两端，偏心子盘计入随父盘自转时的最小投影。投影半径不足 50 px 的局部实例保留挂盘与连接，改配单印，给 48 px 完整细节预算留出 2 px。两种用途的开弧或反色孔盘都按 2.75 秒实际印位试排至多四印，遇到斜环、盘缘或桥路时减量或留空。反色孔盘使用另一种金银色。翻折时印纹、卷须和槽内铭文按投影净空淡出，保留印座轮廓。避让覆盖本层与直接父层的盘、切向桥、弧肋、直梁、支路和三点弧桥，其他层仍按深度排序。

`quality.json` 中，`variant` 是输入的变体号，自动时为 `null`。`candidate` 是实际返回的原始序号，`distribution` 是分布规则，`attempts` 是实际尝试数。`trials` 按尝试顺序记录 `Err` 原因或 `{"Ok":null}`。自动时下标等于原始序号，指定变体时仅有该项。`Sample.rejected` 和 `first_rejected` 只覆盖上一项通过构图检查之后、本项之前的失败，批量输出对应 `rejected` 和可选的 `rejected.png`。无解写 `failure.txt`，继续其他种子，批次结束返回错误。

批量命令末尾加 `--diagnostics` 才输出返回构型的 `rating`，以及标注本批较早相似种子的 `nearEarlier`。比较相同盘数的直属盘，排序后半径逐项差小于 0.09，取初始姿态下盘心两两三维距离的平均绝对差小于 0.1。旋转、镜像、换桥或换饰仍可能入选，需对照线框复核。

先按上文烘焙图集并构建原生程序。以下从种子 0 开始连续生成 100 份，选出 11 号单独调整。

```sh
mkdir -p target/study
cp target/glyphaera/atlas.json target/glyphaera/atlas.png target/study/
target/debug/native target/study --samples 0 100
cp target/study/atlas.json target/study/atlas.png target/study/samples/11/
target/debug/native target/study/samples/11
```

- `--samples FIRST COUNT [--static] [--cast | --composition FILE | --intent FILE | --direct-v1 FILE | --explore COUNT] [--variant INDEX] [--diagnostics]` 共用一次渲染初始化。默认保存到 `samples/<种子>/`，指定变体保存到 `samples/<种子>-<变体号>/`。四态输出 `formation.json`、`quality.json`、1344 × 960 的 `new.png` 和去饰 `wire.png`。静态将 `new.png` 换成 `static.png`。遇到已有输出目录即停，保留此前输出和手工修改。复跑可换空目录。
- 用同一版生成器和图集复现，记录提交、`atlas.json` 的 `atlasId` 与构型种子。图集烘焙种子独立。批量命令只从包加载渲染资源，包内已有的 `formation.json` 不作为生成模板。
- 对照早期版本时在独立目录用 `3524542e` 重跑相同编号。42 号在该版静态和四态分别取 13、21，在 `949abe1` 按总分均取 0，本版默认取 2、4。种子与变体号只在同版内复现。跨版本请直接加载旧 `formation.json` 和配套图集，升级程序后用 `--export` 重建定帧索引。沿用上文 `motion` 的 `--record`，将输入目录换成已复制图集的样本目录。
- 编辑选中样本的 `children`、`links` 或纹样后用原生命令重新打开。原有 `new.png` 保留作对照。给包目录追加 `--export` 可重生成四态 WebP 和定帧索引。发布到 Web 时按上文用 `GLYPHAERA_FORMATION` 指定这一份配置，整包构建。

### 固定构型装配对照

以 OL-2014 附件解压出的 `out/18` 为例，同包还有 14、15、19。各目录含原始 `formation.json` 和种子 37 的图集。这四份存档默认关闭装配。原生窗口按 **D** 原位开关装配，**1–4** 可随时改选。官网入口不变。

```sh
dir=out/18
cargo run --locked -p native -- "$dir"
cargo run --locked -p native --example motion -- "$dir" --ink
target/debug/examples/motion "$dir" --compare | ffmpeg -f rawvideo -pix_fmt rgba \
  -s 2688x960 -framerate 24 -i - -c:v libx264 -pix_fmt yuv420p -preset veryfast -crf 15 compare.mp4
```

`--ink` 固定朔态 2.75 秒，关闭光点和桥上游光，直接输出墨色层，跳过 Bloom。覆盖目录里的 `original.png` 和 `assembled.png`。`--compare` 恢复完整演出，同一姿态左原右新，342 帧。第 0 帧朔，12 盈，108 弦，119 收束中回选盈，150 望，246 弦。录制时钟每步 1/24 秒。

这组实验只处理带风格的图形盘。手动开启装配与根配置 `assembled: true` 使用相同的避让规则。外饰带与同心双轨按槽宽分配刻度和字带，字带避开开框转角。字带、印纹和卷须按投影避让本层与直接父层的盘位、切向桥和直梁。弧桥及更远层的遮挡仍按深度排序。月牙沿差集内缘刻线，在相邻印座之间放卷须。原开孔、交织缺口和线框不变。

## 游戏端独立复用

```sh
mkdir -p target/standalone
cp target/debug/native target/glyphaera/atlas.json target/glyphaera/atlas.png target/glyphaera/formation.json target/glyphaera/posters.json target/standalone/
(cd target/standalone && ./native . --replay)
```

- `crates/rig` 的四态结构、演出曲线与改选规则，`crates/draw` 的 Bevy 场景、取景、顶点批次、切向双轨、遮罩、距离场采样和 `shaders/silver.wgsl` 编进两个宿主。默认入口保留 `draw::Pack::open`、`Poster::restore` 和 `Scene::new`。使用外部配置时用 `Pack::with_formation` 打开三份字节，用 `Scene::with_formation` 新建或 `poster.restore_with(&pack.release_id, &pack.formation)` 接管，之后照常调用 `Scene::select/advance` 与 `Renderer`。
- 外置文件携带图页、逻辑图元、构型、四态定帧凭据与重放时间。原生负责 winit 输入、表面呈现和纹理回读。浏览器负责设备与画布、`bridge-v1`、产品映射、选择意图和可见载体。共用部分无需 DOM、网页时钟、计算着色器或在线解析 SVG。
- `--replay` 先验完整索引，再从朔定帧在同一场景遍历 12 个方向，45.6 秒开始途中改选并重复选择。输出 `frames/000.png` 至 `549.png`，896 × 640、每 0.1 秒采样。隔离目录逐帧与原生基准字节一致。置换候选页或把候选整套图集配旧索引均在出帧前拒收。浏览器混页和单条旧定帧均停在静态。

## 2K 同源对照

测量代码 `8c25837`，基点 `729f1e4`。母版、排布、编排和 WGSL 未动。发布 `releaseId` 前缀 `94fd82911f5a`，`atlasId` 为 `212ed9a69512…`。构型源码与 WGSL 的 SHA-256 前缀分别为 `187afe1f7b10`、`a73fea8c7a7e`。

```sh
# 先生成基准。对照另需 KTX-Software 4.4.2 的 ktx 命令
cargo run --locked -p bake --example ktx
mkdir -p target/pair
cp target/glyphaera/atlas.json target/glyphaera/atlas.png target/pair/
target/debug/native target/pair --frames
target/debug/native target/ktx --frames
```

`target/ktx/candidate.json` 标识独立候选。输入为验证过的线性 RGBA8 原始字节，UASTC 质量 3、单线程、Zstd 18，直通 Alpha。离线转回 RGBA8 后以无损 PNG 封装到独立的 `atlas.json` 对照包，两端走原渲染器。种子 37、UV、曝光、采样时钟和投影相同。另取 1344 × 960 四态正视与偏航 38° 的斜视帧。

| 单页 2048² | PNG 基准 | KTX2 候选 |
| --- | ---: | ---: |
| 文件 B | 1,643,466 | 588,934 |
| 图页传输 B | 968,992（br） | 588,934（Zstd，文件计数） |
| 新增转码器 br B | 0 | 203,605 WASM + 13,699 JS |
| 页与解码增量合计 B | 968,992 | 806,238 |
| 实际上传 / 推算纹理净驻留 | RGBA8Unorm，16 MiB | RGBA8Unorm，16 MiB |
| 本机热跑 10 次中位 | 原生 release 图集验证与解码 61.5 ms | Node 中 Basis 转 RGBA8 64.3 ms |

候选解码器取自 three@0.188.0 的 `examples/jsm/libs/basis`，独立实验，未引入项目。JS/WASM 原始 57,529 / 527,333 B。初始化 87.0 ms，首转 103.9 ms，线性内存 24,772,608 B。所得字节与 `ktx extract --transcode rgba8 --raw` 一致。两种计时宿主不同，均不含网络。候选合计为文件测算，浏览器对照实际加载的是转码后的无损封装。未测 BC7 / ASTC 直传。两端只建一层纹理，驻留按 2048² × 4 算，不含驱动分配开销。

**发布保留无损 PNG。** 转码后按 RGB 中值跨过 0.5 统计，四枚纹章有 780 个内侧采样变外、910 个反向变化，十枚字形为 140 / 137。望态正视中心框 `x ∈ [550,790), y ∈ [420,640)` 内有 136 个像素的绿色通道差超过 32/255，最大 151/255。朔态上方细字区最大差 81/255。弦态斜视中心最大差 71/255。550 帧间的有符号差值再作相邻帧差，第 260→261 帧峰值达 174/255，局部边缘有跳动风险。省下约 163 KB 无法抵偿细线损伤。

WGSL 明确采 LOD 0。另用线性方框均值对整页降采样，在每个图元 UV 边界与仅保留该图元及其留边的结果比较。两版在 4×、8× 下无邻片通道贡献，16× 时均有 44 处图元受影响，单通道加权贡献最高 47.8/255。此为压力实验，不给发布页启用低级 mip。

## 发布账本

Debian 12 x86-64，Xeon Platinum 8259CL、RTX 2080 SUPER，Rust 1.101.0、Node 24.21、Binaryen 134。下表按响应体字节计，不含 HTTP 头。Brotli 使用 Node 默认参数。服务器禁缓存，Chrome 159 的资源计时与本地响应长度交叉核对。

| 文件 | 原始 B | -Oz B | 原始 br B | -Oz br B |
| --- | ---: | ---: | ---: | ---: |
| WebGPU WASM | 1,356,173 | 1,149,743 | 329,662 | 341,580 |
| WebGL2 WASM | 3,581,853 | 3,134,452 | 884,320 | 921,008 |
| GPU / GL 胶水 | 64,313 / 73,688 | — | 10,544 / 9,804 | — |
| HTML / CSS / JS（含交接） | 3,107 / 7,401 / 11,248 | — | 1,157 / 2,110 / 3,574 | — |
| 品牌图 / 定帧索引 / 图集清单 | 307 / 1,913 / 23,749 | — | 190 / 423 / 1,581 | — |

两包均独立构建并校验 `wasm-opt -Oz`。本次 -Oz 使 br 分别增大 11,918 / 36,688 B，故按 br 较小者发布匹配的原文件与压缩副本。两包均低于 3–4 MB 目标。朔入口含一次品牌图请求，静态 152,919 B，WebGPU **1,464,121 B**，WebGL2 **2,018,039 B**。在 GPU 包取完后令设备申请失败，GL 增量 894,124 B，实收 **2,358,245 B**，图集只取一次。另作 favicon 请求的导航会再取 190 B。静态连选弦、盈增加 293,642 B。

| 首屏 | 原 Q88 B | 发布质量 / B | 原图至 WebP 灰度 MAE，原 → 新 |
| --- | ---: | ---: | ---: |
| 朔 | 169,164 | 83 / 145,888 | 1.30 → 1.51 |
| 弦 | 209,196 | 75 / 146,280 | 1.33 → 1.97 |
| 盈 | 162,308 | 85 / 147,362 | 1.25 → 1.37 |
| 望 | 181,102 | 80 / 149,814 | 1.35 → 1.67 |

均保持 1344 × 960。在桌面暂停首个可见帧的下一次推进，叠合接管前后原尺寸截图。月面与纹章、上方字带、左右骨架四区，在 ±4 px 整数平移中最小化灰度 MAE。两后端 × 四态 × 四区均为零位移，MAE 为 0.389–2.071 灰级。强制 Vulkan 的无头 Chrome 曾出现有回执但截图空白，改用 X11 窗口实拍，下列结果只计窗口模式。

## 桌面实测与真机入口

Chrome 159.0.8154.112，X11 虚拟显示，ANGLE Vulkan，1440 × 900、DPR 1，localhost 无限速。禁用 HTTP 缓存，单浏览器交替导航，第一轮 GPU 含首次初始化。加载时实点 `01 → 02 → 03`，趋稳后点 `04`。各后端 3 次，每次约 9.3 秒。时间从导航起算，取中位（范围）。内存为每 100 ms 采样的 Chrome 进程树 RSS 和的最高值，含浏览器与共享页重复计数，仅作代理。

| 路径 | 可操作 ms | 首次选择生效 ms | 首个可见实时帧代理 ms | 峰值 MiB |
| --- | ---: | ---: | ---: | ---: |
| WebGPU | 30.8（25.8–625.7） | 65.4（51.4–652.4） | 456.2（397–1163.8） | 1483 |
| WebGL2 | 25.6（24.3–31.8） | 96.3（70.5–99） | 465.4（451–475.1） | 1458 |
| GPU 启动失败转 GL，1 次 | 32.0 | 64.9 | 510.4 | 1528 |
| 双不可用转静态，1 次 | 32.8 | 64.9 | 不适用 | 1389 |

| 阶段 | GPU 样本数 · P50 / P95 ms | GL 样本数 · P50 / P95 ms |
| --- | --- | --- |
| 稳态 | 384 · 16.7 / 16.8 | 385 · 16.7 / 16.7 |
| 收束 | 339 · 16.7 / 16.8 | 338 · 16.7 / 16.8 |
| 重排 | 468 · 16.7 / 16.7 | 472 · 16.7 / 16.8 |
| 展开 | 486 · 16.7 / 16.8 | 486 · 16.7 / 16.8 |

GPU 超过 25 ms 的间隔出现在第 1 轮收束 1.21 s、第 2 轮稳态 4.54 / 5.28 s、第 3 轮收束 5.46 / 5.66 s，最长 33.4 ms。GL 最长 16.8 ms。转码后候选另测各一轮，GPU / GL 分别 561 / 560 帧，P95 分别 16.7 / 16.8 ms，进程树峰值 1173 / 1207 MiB，未计在线转码。帧间隔来自 rAF，不等于 GPU 执行时间。另限速至接管前完成连选，展开时改望、反选朔并重复，均维持单画布。运行中丢失 GL 上下文后切回望态 WebP。

**Android 手机和 iOS Safari 真机待验**。当前环境未连接真机，392 × 860 仅为桌面 Chrome 窄屏布局取证。两类设备的后端可用性、网络、时延、内存、叠合、持续帧率均未确认。

1. 在可访问的 HTTPS 版本目录打开 `?profile&phase=01`，记录机型、系统、浏览器、DPR、视口、网络、缓存状态。用远程检查器禁缓存，按上面顺序点选三轮。分别验证 GPU、禁用 GPU 后的 GL 和减少动态效果下的静态入口，记录实际失败阶段。
2. 读取 `window.glyphaera`。只有 URL 带 `profile` 时才采集，最多记录 3600 个间隔，无上报。`ready` 是事件绑定完成，`selected` 是首次不同目标反映在导航上，`live` 是画布变为可见后第一次 rAF 执行绘制的时刻。用录屏逐帧核对真实呈现及取景变化。`frames` 按时间戳、未截断间隔和引擎实际拍名分组，`failures` 记录失败环节。
3. 保存网络响应体、取景一致的截图和系统内存时间线。Safari 可用 Web Inspector 与 Instruments，无法读取的指标单列缺口。未验证的真机不计入 60 fps 结论。

```sh
cargo test --locked
node --test web/tests/handoff.test.mjs
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
```
