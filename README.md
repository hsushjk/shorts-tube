<div align="center">

<img src="web/static/icons/icon.svg" width="104" height="104" alt="shorts-tube">

# shorts-tube

**自托管的短视频服务。** 
模仿`Emby`和`Tiktok`，面向局域网与不便上网的受限环境

<p>
  <img src="https://img.shields.io/badge/license-GPL--2.0-blue" alt="license">
  <img src="https://img.shields.io/badge/rust-1.88%2B-orange" alt="rust">
  <img src="https://img.shields.io/badge/platform-linux%20x86__64%20%7C%20i686%20%7C%20aarch64%20%7C%20armv7-lightgrey" alt="platform">
</p>

<p>
  <a href="#快速开始">快速开始</a> ·
  <a href="#功能">功能</a> ·
  <a href="docs/member-guide.md">成员指南</a> ·
  <a href="#管理">管理</a> ·
  <a href="#从源码构建">从源码构建</a>
</p>

</div>

<img width="1902" height="1119" alt="image" src="https://github.com/user-attachments/assets/2df76cfb-2781-474b-80bf-a1381234ebe7" />

## 快速开始

需要 shortstube二进制、`web/` 目录和 `ffmpeg`。

> 配置文件首次启动时自动生成，其余设置都在网页端完成。

```bash
tar -xzf shorts-tube-v1.1.0-linux-x86_64.tar.gz
cd shorts-tube-v1.1.0
./shortstube
```

发布包按平台区分：`linux-x86_64`、`linux-i686`、`linux-aarch64`、`linux-armv7`；包内目录名统一为 `shorts-tube-v1.1.0`。

打开 `http://<主机ip>:7879`，注册第一个账号（自动成为管理员），然后在侧栏「管理服务器 → 媒体库」添加媒体目录，点「扫描媒体库」即可。默认监听 `0.0.0.0:7879`。

- 发布包：[Releases](https://github.com/hsushjk/shorts-tube/releases/latest)
- 也可以从源码构建，见[从源码构建](#从源码构建)
- 进程守护、配置文件与备份见[部署](#部署)与[配置](#配置)

## 功能

### 用户体验

- **竖屏滑动推荐流**：打开即全屏播放，上滑(鼠标滚轮)切换，接近末尾自动预取下一页；带种子的随机排序，每次登录或刷新都是新顺序，同一轮不重复。
- **横屏视频与沉浸模式**：竖屏设备上播放横屏视频时，画面会比原先再向上移动（原 42% 基础上再上移画面高度的 1/3，3px→1px），画面下方出现「全屏观看」按钮，点击进入卡片全屏横屏播放且不会自动切到下一条；横屏设备保持原样。沉浸模式为单纯全屏（等同 F11，不再隐藏侧栏与顶栏）。
- **手势与键盘**：轻点暂停/继续，长按 2 倍速并显示进度冲刺效果，松手恢复；`↓`/`j` 下一个，`↑`/`k` 上一个，空格暂停，`m` 静音，`Esc` 收起浮层。
- **可拖动的进度条**：悬停或拖动时加粗并显示 `当前 / 总时长`，移动端有足够宽的拖动响应区。
- **弹幕与字幕**：自动加载同名 `.ass` 弹幕（滚动、定位、颜色、字号、多轨，自动分配轨道防重叠）与 `.srt`/`.vtt` 字幕；播放器内循环切换「自动 → 各字幕轨 → 关闭」，弹幕另有独立开关与字号。
- **断点续播**：登录用户的进度保存在服务端，匿名访客保存在浏览器；换设备继续播放，片头片尾 2 秒内不记录。
- **搜索、收藏与足迹**：搜索同时匹配标题、分区与目录路径；收藏与足迹分页展示，足迹按天分组并显示时间，支持「管理」模式全选、反选与批量删除。
- **多用户与分区**：未登录可浏览公共分区，登录后按成员权限查看对应分区；管理员在管理页添加成员、调整角色权限或重置密码。
- **界面个性化**：黑白扁平界面，浅色/深色主题、界面缩放、弹幕字号与开关、静音状态、播放倍速、语言（中文 / English / 跟随系统）即时生效；偏好写入 cookie，登录后同步到服务端。
- **公告与入口**：管理员的 Markdown 公告以弹窗展示（每会话一次，可关闭）；侧栏底部可放置管理员配置的入口（链接、Markdown 弹窗或浏览器指令）。
- **PWA**：可安装为应用，图标、名称与启动画面跟随品牌设置；离线时仍能打开外壳页面。
- **启动画面**：进入时显示品牌 logo 与名称，配色跟随主题，可在管理页关闭。

### 维护

- **单二进制部署**：Rust + axum + SQLite，产物约 10 MB，另加一个 `web/` 目录；除 `ffmpeg` 外无运行时依赖。首次启动自动生成配置，注册首个账号即为管理员，之后的一切都能在网页端完成。
- **索引复用**：媒体索引保存在 SQLite 中，重启后直接复用、毫秒级就绪；扫描手动触发，不会在启动时重扫。
- **强制预处理流水线**：扫描始终按「扫描 → 检测编码 → 如有需要则转码 → 抓取封面 → 发布」执行，没有开关可关闭；新入库的视频在整条流水线完成前保持隐藏，不会出现在推荐流、搜索或收藏中。主动触发只有「扫描媒体库」一个按钮；被动触发为空闲时段且无人在线（登录用户与访客都计入）时自动执行同一流程。
- **在线人数与自动化提示**：访客与登录用户一样上报心跳（浏览器生成稳定 sid，Kokona-Radio 方式；无 sid 时以 IP 兜底），最近 25 秒内有心跳即在线。空闲自动扫描运行期间打开页面会看到「自动化工作执行中，期间可能会带来卡顿」提示。
- **转码与封面设置**：转码清晰度（1080p/720p/480p/360p）、另存 `.transcoded.mp4` 副本或覆盖原文件、封面宽度、封面并发数（1-8）、自动扫描时段都在「媒体库」页设置并写回 `config.toml`；自动扫描只在该时段内且无人在线时运行。
- **推荐流实现**：SQLite 内 `st_rank(seed, id)`（带种子的 splitmix64）配合游标分页，过滤、排序、分页都在 SQL 中完成，不把整个媒体库载入内存。
- **安全与运维**：登录与注册限速，可关闭开放注册；`/api/view` 只记录可见媒体；`/healthz` 返回状态与版本（数据库不可用时返回 503 与 `degraded`）；`trust_proxy` 开启后限速与日志使用 `X-Forwarded-For` 最右侧地址（由可信反向代理追加的那一跳）；会话每小时清理；管理页底部可重启或关闭服务。
- **维护模式**：非管理员只看到 logo、品牌名、「维护中」与自定义文案；连击 logo 5 次显示管理员登录入口。
- **在线人数**：登录用户与访客均计入，每 10 秒心跳，最近 25 秒内有心跳即在线。
- **测试与校验**：`cargo test` 覆盖 Range 解析、字幕转换、随机分页、进度存取、转码判定、流水线状态与访客在线判断；`tests/` 含冒烟、浏览器 e2e 与流水线集成测试；`scripts/check.sh` 一次跑完 JS 语法检查、单元测试与严格模式 clippy。

## 部署

解压发布包或自行构建后，将二进制与 `web/` 放在同一目录，从该目录启动。以 `/opt/shorts-tube` 为例：

```bash
mkdir -p /opt/shorts-tube
cp shortstube /opt/shorts-tube/
cp -r web /opt/shorts-tube/
cd /opt/shorts-tube && ./shortstube
```

路径解析规则：

- 配置文件：第一个参数 → `./config.toml` → 二进制所在目录的 `config.toml`；都不存在时自动创建。
- `data_dir`：`server.data_dir`（默认 `data`），相对进程工作目录解析；建议从部署目录启动或写绝对路径。
- `web/`：相对二进制所在目录解析。

### 进程守护

项目不内置 systemd unit，怎么做进程守护由服务器所有者自行选择。supervisor 示例：

```ini
; /etc/supervisor/conf.d/shorts-tube.conf
[program:shorts-tube]
command=/opt/shorts-tube/shortstube /opt/shorts-tube/config.toml
directory=/opt/shorts-tube
user=shortstube
autostart=true
autorestart=unexpected
startsecs=2
stopasgroup=true
```

`autorestart=unexpected` 让管理页「关闭服务」正常退出后保持停止、崩溃时自动拉起；「重启服务」由进程自身 re-exec，不依赖守护进程。使用 systemd 时不要只允许写 `data/`，管理页修改媒体库或监听地址需要写 `config.toml`。服务账号需对媒体目录有读权限、对 `data/` 与配置目录有写权限；

## 配置

完整选项见 [`config.example.toml`](config.example.toml)，每个键存在哪里、谁覆盖谁，见 [`docs/CONFIG.md`](docs/CONFIG.md)（唯一的优先级权威说明）。绝大多数设置可直接在管理页修改：

| 位置 | 内容 |
| --- | --- |
| 管理页 · 服务器 | 监听地址与端口、信任反向代理、品牌名/副标题/logo、维护模式与文案、开放注册、启动画面、重启、关闭 |
| 管理页 · 媒体库 | 媒体目录的增删改（「添加媒体库」可多次点击叠加多个页内小表单，各自可取消）、「扫描媒体库」按钮、视频扩展名、缩略图宽度与并发数、转码清晰度与覆盖方式、自动扫描开关与时段、日志落盘开关 |
| 管理页 · 成员/公告/自定义按钮 | 成员与角色、Markdown 公告、侧栏自定义入口 |
| `config.toml`（手工） | `data_dir` 等（媒体相关设置也可在管理页媒体库设置里修改并写回） |

管理页保存时会保留文件中的注释与排版。媒体库的 `id` 决定索引、收藏与观看历史的归属，创建后不要修改；`allowed_users = []` 表示匿名与所有登录用户可见，非空列表仅列表中用户及管理员可见。

## 管理

侧栏底部「管理服务器」包含 8 个页签，表单布局一致：

- **概览**：在线人数、视频/媒体库/成员数量、版本、公告、品牌与预处理状态（正在扫描/空闲及最近一次计数）。
- **媒体库**：新增/编辑/删除、单一「扫描媒体库」按钮与进度状态、媒体与预处理设置（扩展名、缩略图宽度与并发数、转码清晰度与覆盖方式、自动扫描时段）。媒体目录或设置变更后会自动重新执行一次流水线。
- **活动**：内存中的操作流（登录/播放/收藏/管理操作/扫描完成），带级别与时间，超出上限后滚动淘汰最旧记录。
- **成员**：新建、切换角色、重置密码、删除（不能删除自己或最后一名管理员）。
- **公告**：Markdown 内容，在推荐流以底部弹窗显示。
- **自定义按钮**：打开链接或 Markdown 弹窗，可限制仅管理员可见。
- **服务器**：监听地址与端口、信任反向代理、品牌、维护模式、开放注册、启动画面、重启与关闭。

连续点击侧栏品牌 5 次可切换播放调试浮层，该状态不持久化。面向普通成员的操作说明见 [docs/member-guide.md](docs/member-guide.md)。

## 从源码构建

需要 Rust 1.88+ 与 `PATH` 中的 `ffmpeg`。

```bash
cargo build --release
cargo test --release
```

二进制位于 `target/release/shortstube`。GitHub Actions（`.github/workflows/build.yml`）执行 JS 语法检查、严格模式 clippy、单元测试、ffmpeg 流水线集成测试与 release 构建，并上传 `shorts-tube-v<版本>-linux-x86_64.tar.gz`。

本地校验与针对运行中服务的测试：

```bash
scripts/check.sh

BASE=http://127.0.0.1:7879 tests/smoke.sh
ADMIN_USER=admin ADMIN_PASS=secret BASE=http://127.0.0.1:7879 tests/smoke.sh

# 浏览器测试需要先以 --remote-debugging-port=9222 启动 Chromium
BASE=http://127.0.0.1:7879 node tests/e2e.mjs
ADMIN_USER=admin ADMIN_PASS=secret BASE=http://127.0.0.1:7879 node tests/e2e-admin.mjs

# 管理端接口集成测试（自建临时实例与临时库，不碰生产数据）
bash tests/admin_api.sh target/release/shortstube

# 在 7896 端口启动临时实例，不影响生产数据
tests/transcode.sh
```

<details>
<summary>项目结构</summary>

```
src/main.rs              启动、监听、定时清理、空闲自动扫描 tick
src/config.rs            配置结构与 TOML 读写（保留注释与排版）
src/db.rs                SQLite 索引、用户、会话、收藏、历史、进度、偏好、设置
src/scan.rs              增量扫描（stat 对比、ffprobe 编码探测、空挂载保护）
src/pipeline.rs          强制预处理流水线（扫描→编码→转码→封面→发布、空闲自动触发）
src/presence.rs          在线判断（登录用户与访客 sid/IP 心跳）
src/auth.rs              Argon2 密码与会话 cookie
src/state.rs             共享状态、媒体库可见性、在线状态
src/subs.rs              伴随字幕收集（ass/srt/vtt）与 SRT 转 VTT
src/transcode.rs         转码执行（判定、转换、覆盖与副本）
src/thumbs.rs            抽帧、失败标记、并发去重
src/routes/              路由与中间件（session / content / media / admin / brand）
web/index.html
web/static/app-core.js   核心模块：DOM/API 封装、全局状态、侧栏与布局、文本处理（含统一转义）
web/static/app-player.js 推荐流、播放器、手势、进度条、调试浮层
web/static/app-lists.js  搜索、收藏、足迹、分页、列表编辑
web/static/app-admin.js  管理页各页签
web/static/app-ass.js    ASS 弹幕解析与渲染（多轨）
web/static/app.js        入口模块：全局事件绑定、启动流程、公告/维护/自定义按钮
web/static/prefs.js      cookie 偏好（经典脚本，首屏前执行以避免主题闪烁）
web/static/i18n.js       中英文界面翻译（ES module）
web/static/sw.js         Service Worker（网络优先）
web/static/style.css     黑白扁平样式表
tests/                   冒烟、浏览器 e2e、流水线集成测试
scripts/check.sh         JS 语法检查、cargo test、clippy
docs/member-guide.md     成员使用说明（中文）
```

</details>

<details>
<summary>HTTP 接口</summary>

认证使用 cookie（`st_session`，HttpOnly，SameSite=Lax，30 天）或 `Authorization: Bearer <token>`。

```
# 账号与状态
POST /api/register  /api/login  /api/logout  /api/password
GET  /api/me                当前用户、品牌、可见媒体库、偏好、维护状态
GET  /api/libraries         可见媒体库（分区）
GET  /api/prefs             PUT 同步界面偏好
POST /api/presence          在线心跳（登录用户与访客，sid/IP）
GET  /api/pipeline          预处理流水线状态（客户端自动化提示）
POST /api/progress          保存播放进度

# 内容
GET  /api/feed?limit=&seed=&cursor=&library=&folder=   （offset ≤ 5000，更深的翻页须用 cursor）
GET  /api/search?q=&limit=&offset=    同时匹配标题、分区与目录路径
GET  /api/folders  /api/category?folder=
GET  /api/media/{id}        单个条目（字幕、转码标记、续播位置）
GET  /api/video/{id}        视频流（Range）
GET  /api/poster/{id}       封面（缺失时按需抽帧）
GET  /api/ass/{id}?track=   ASS 弹幕
GET  /api/sub/{id}/{idx}    SRT/VTT 字幕（SRT 转为 WebVTT）
GET  /api/likes  /api/history   收藏与足迹（分页，含 viewed_at）
POST /api/likes/delete  /api/history/delete
GET  /healthz               状态与版本（DB 异常时 503）

# 管理（需要管理员）
POST /api/admin/scan        手动触发「扫描媒体库」（完整流水线）
GET  /api/admin/scan/status 流水线进度、待转码/失败计数、已发布数量
GET  /api/admin/libraries   POST 新增；PUT/DELETE /api/admin/libraries/{id}
GET  /api/admin/users       POST /api/admin/users/create  /delete  /password
PUT  /api/admin/users/role
GET  /api/admin/stats       概览（含在线人数、流水线状态与待转码/封面计数）
GET  /api/admin/thumbnails/status  封面生成状态（活跃任务与未就绪数量）
GET  /api/admin/problems?kind=probe|transcode|missing|pending  问题文件清单（探测/转码失败、缺失、待处理）
GET  /api/admin/settings
PUT  /api/admin/announcement  /api/admin/maintenance  /api/admin/registration  /api/admin/splash
GET  /api/admin/branding    PUT 上传/改名；POST /api/admin/branding/reset
PUT  /api/admin/custom-button
PUT  /api/admin/server      host/port/trust_proxy/extensions/thumb_width/thumb_workers/transcode_height/transcode_overwrite/idle_scan_start/idle_scan_end
POST /api/admin/restart  /api/admin/shutdown
```

</details>

## 备份与恢复

停服时直接复制整个 `data/` 目录即可。运行中建议用 SQLite 在线备份，再与其他目录一起归档：

```bash
sqlite3 data/shorts-tube.db ".backup data/backup.db"
```

恢复时放回 `data/` 与 `config.toml` 并挂载媒体路径；若有隐藏中的待处理条目，点一次「扫描媒体库」或等空闲自动扫描即可继续完成转码与封面。

## 已知限制

- 浏览器兼容性依赖原生 `<video>`：发布前会强制转码为 H.264/AAC，无法转码的文件保持隐藏并计入失败数。
- 流水线一次只跑一条；覆盖模式会修改媒体目录中的文件，首次使用前请确认有备份。
- 服务使用 SQLite 单文件数据库，适合单机与中小规模媒体库。
- 前端为原生 ES modules，无打包步骤：`web/index.html` 只加载入口 `static/app.js`，其余模块通过 `import` 显式依赖；`app-core.js` 不反向依赖上层模块，跨层调用经由其导出的 `hooks` 注册表。浏览器需支持 `type="module"`（2018 年后的 Chrome/Edge/Safari/Firefox 均可）。修改脚本后刷新即可生效，Service Worker 会对静态资源做网络优先回退。

## 许可

[GPL-2.0](LICENSE)。项目与 Emby、Jellyfin、抖音等仅模仿，无关联，未复制代码。

## 日志与活动

- **日志**（管理页「媒体库」底部）：记录扫描、编码、转码、封面各阶段，格式如「扫描 1234/5678」「编码 xxx/xxx」「转码 xxx/xxx」「封面 xxx/xxx」；默认仅保存在内存中，500 条滚动淘汰（上限可通过 `PUT /api/admin/log-limit` 调整，1-5000），开启「日志落盘」后同时异步写入磁盘。任务结束后汇总显示各阶段计数，并把本次所有 `warning` / `error` 明细逐条列在下方。「清空」按钮会同时清除内存与落盘文件。
- **任务**：概览与媒体库页显示「扫描 xxx/xxx · 编码 xxx/xxx · 转码 xxx/xxx · 封面 xxx/xxx」进度；手动点击「扫描媒体库」和空闲自动扫描都会让在线页面看到「自动化工作执行中，期间可能会带来卡顿」提示（通过 `POST /api/presence` 返回，无需刷新）。
- **活动**（管理页「活动」页签）：模仿 Emby 的活动流，记录登录/注册/退出、播放视频、收藏/取消收藏、管理员操作（扫描、增删媒体库、成员管理、设置变更等）与扫描完成事件，带 `who`、级别（info/warning/error）、时间；默认仅保存在内存中，500 条滚动淘汰，开启「日志落盘」后同时写入磁盘；「清空」按钮会同时清除内存与落盘文件。
- **被动扫描开关**：`media.idle_scan_enabled`（管理页「媒体库 → 自动扫描」开关，默认开启），关闭后不再在空闲时段自动扫描；开启时只在空闲时段且无人在线（含访客）时执行。


## 管理页全局保存

管理页右上角（顶栏）有唯一的「保存」按钮，点击后一次性保存全部页面的改动（服务器、品牌、媒体库、媒体与预处理设置、公告、自定义按钮、维护/注册/启动画面开关、新增与编辑的媒体库）。有未保存改动时旁边显示黄色「未保存」标记；此时离开管理页会弹出浏览器原生确认，关闭或刷新浏览器标签页也会触发浏览器自带的离开确认。

## 运维注意事项

- **登录限流**：登录/注册按来源地址限流（10 次/分钟），成功登录也计数。多个成员在同一 NAT/路由器后共用一个地址时会互相挤占额度；内网互信环境可放宽，公网部署建议保持默认。
- **反向代理**：`trust_proxy = true` 时取 X-Forwarded-For 的**最右侧**地址（即你的代理追加的那一跳）；它左侧的地址全部来自客户端，可被伪造。
- **HTTPS**：会话 Cookie 目前不带 `Secure` 标志（局域网 HTTP 是默认场景）。如果你上了 HTTPS，请在反向代理层加 `Cookie Secure` 或直接启用 HSTS。
- **跨站请求伪造（CSRF）**：Cookie 使用 `SameSite=Lax` 且 JSON 接口受预检保护，但无请求体的管理 POST（扫描/重启/关机/清空日志）没有 Origin/Host 校验。同站页面或可直连本机的跨站简单 POST 仍可能带上 Cookie；仅监听内网地址，或在反向代理层拒绝非预期的 `Origin`/`Host` 头后再暴露到公网。
- **生产目录清理**：每次部署前会自动备份旧二进制/网页为 `shortstube.bak-*` / `web.bak-*`，建议定期清理这些备份避免占用磁盘。
