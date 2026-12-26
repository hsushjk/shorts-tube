# shorts-tube

面向局域网与受限环境的自托管短视频服务。媒体从本地目录建立索引，以竖屏滑动推荐流播放；支持 ASS 弹幕、SRT/VTT 字幕、多用户与分区（媒体库）权限、PWA 安装、i18n（目前仅支持中英文）、预转码队列与断点续播。

使用 Rust、axum 与 SQLite 构建，部署形态为单个二进制文件加 `web/` 目录；缩略图、编码探测与转码依赖 `ffmpeg`。

## 功能特性

- **索引复用** 媒体索引保存在 SQLite 中，重启后直接复用，服务毫秒就绪；扫描需要在管理页手动触发。若媒体库路径缺失或未扫到任何文件，系统保留原有索引，并由管理员确认后才标记缺失。
- **两段式扫描。** 先按 size 与 mtime 建立索引（只读目录项，约 9,000 个视频数秒完成），再对新增或变更的文件调用 ffprobe 记录容器与视频/音频编码、分辨率；已探测过的文件不会重复探测。管理页「媒体库」提供「重新探测编码」以强制刷新。同目录伴随字幕在同一次扫描中收集。
- **按需缩略图。** 首次请求封面时用 ffmpeg 抽帧并缓存到磁盘；失败的抽帧会留下 `.failed` 标记避免重复尝试。后台预热的 worker 与按需请求之间会去重。
- **推荐流。** 排序使用 SQLite 内的 `st_rank(seed, id)`（带种子的 splitmix64）配合游标分页，翻页稳定且不重复；每次登录或刷新都会换新种子。过滤、排序与分页都在 SQL 中完成，不把整个媒体库载入内存。
- **弹幕与字幕。** 扫描时收集同名 `.ass`、`.srt`、`.vtt`（包括 `video.en.srt`、`video.zh.ass` 这类带语言标签的变体）。ASS 在页面内渲染（滚动、定位、颜色、字号、多轨）；SRT 转为 WebVTT 交给原生 `<track>` 元素。字幕按钮按「自动 → 各轨道 → 关闭」循环。
- **预转码队列**（`[media] transcode = true`，默认关闭）。扫描时按探测到的容器与编码分流：浏览器可直接播放的立刻进入目录；需要转换的（容器不在 mp4/m4v/webm/mov 内，或视频编码不在 H.264/VP8/VP9/AV1/Theora 内，或音频编码不在 AAC/MP3/Opus/Vorbis/FLAC 内）进入待转码队列，转换完成前不出现在推荐流、搜索与分区里。后台 worker 一次转换一个文件，可在「空闲时段」（默认 02:00–06:00，支持跨夜）或「导入后立即」执行；转换后按设置写入同目录的 `.transcoded.mp4` 副本并保留原文件，或覆盖/删除原文件。失败的条目记入队列计数，可在管理页一键重新排队。
- **断点续播。** 登录用户的播放位置保存在 `progress` 表，匿名访客使用 `localStorage`；片头或片尾 2 秒内的位置不保存。
- **PWA。** manifest 为动态生成，安装后的应用名称与图标随后台品牌修改同步；Service Worker 采用网络优先加离线外壳回退。
- **界面。** 扁平风格，支持浅色/深色主题、界面缩放、弹幕字号与语言（中文、English 或跟随系统）；偏好保存在 cookie，登录后同步到服务端。
- **启动画面。** 进入页面时显示品牌 logo 与名称约 1 秒，配色跟随当前主题；可在管理页「服务器」页签关闭。
- **管理页**（侧栏「管理服务器」）：概览（在线人数、扫描状态、公告、品牌、版本）、媒体库（新增、编辑、删除、扫描、重新探测编码与冲突确认）、成员、Markdown 公告弹窗、侧栏自定义按钮（打开链接、Markdown 弹窗或执行浏览器 console 命令）以及服务器设置（监听地址、信任反向代理、品牌、维护模式与文案、开放注册、启动画面、重启与关闭）；扫描、编码探测与转码队列（开关、时机、空闲时段、覆盖或副本、输出高度、队列计数）位于媒体库页签。
- **维护模式。** 非管理员只能看到 logo、品牌名、「维护中」及自定义文案；连续点击 logo 5 次显示管理员登录入口。
- **在线人数。** 仅统计登录用户：每 20 秒上报心跳，最近 60 秒内有心跳即视为在线；匿名请求不计入。
- **基础防护与运维。** 登录（每 IP 每分钟 10 次）与注册（每 IP 5 分钟 5 次）滑动窗口限速；管理页可关闭开放注册；`/api/view` 仅记录可见媒体；`GET /healthz` 返回运行状态；开启 `trust_proxy` 后限速与访问日志使用 `X-Forwarded-For` 的首个地址。

## 环境要求与构建

- Rust 1.75 或更新版本
- `PATH` 中可用的 `ffmpeg`

```
cargo build --release
cargo test --release
```

二进制输出到 `target/release/shortstube`（约 10 MB）。

GitHub Actions（`.github/workflows/build.yml`）会执行 JavaScript 语法检查、严格模式 clippy、单元测试与 release 构建，并上传打包产物（`shorts-tube-linux-x86_64.zip`，内含二进制与 `web/`）。

开发检查（JavaScript 语法、单元测试、严格模式 clippy）：

```
scripts/check.sh
```

针对运行中服务的测试脚本：

```
BASE=http://127.0.0.1:7879 tests/smoke.sh
# 可选管理接口检查：ADMIN_USER=... ADMIN_PASS=... BASE=... tests/smoke.sh

# 浏览器测试需先以 --remote-debugging-port=9222 启动 Chromium
BASE=http://127.0.0.1:7879 node tests/e2e.mjs
ADMIN_USER=fuqing ADMIN_PASS=... BASE=http://127.0.0.1:7879 node tests/e2e-admin.mjs
ADMIN_USER=fuqing ADMIN_PASS=... BASE=http://127.0.0.1:7879 node tests/e2e-splash.mjs

# 在 7896 端口启动临时实例，不影响生产数据
tests/transcode.sh
```

## 部署

只需要二进制、`web/` 目录和 ffmpeg；配置文件会在首次启动时自动生成，其余设置都可以在网页端完成。以 `/opt/shorts-tube` 为例：

```
mkdir -p /opt/shorts-tube
cp target/release/shortstube /opt/shorts-tube/
cp -r web /opt/shorts-tube/
cd /opt/shorts-tube && ./shortstube
```

也可以用 GitHub Actions 构建的产物 `shorts-tube-linux-x86_64.zip`（解压即含二进制与 `web/`）。

默认监听 `0.0.0.0:7879`。浏览器打开 `http://<主机>:7879`，注册第一个账号（自动成为管理员），然后在「管理服务器」里完成日常配置：

- **媒体库**：添加/编辑/删除媒体目录并扫描（新增或修改路径后会自动扫描；扫描冲突会弹窗确认）
- **成员**：新建成员、切换角色、重置密码、删除
- **公告 / 维护模式与文案 / 品牌名称与 logo / 启动画面 / 自定义按钮 / 开放注册**
- **服务器**：监听地址与端口（保存后需重启生效）、重启服务、关闭服务

监听地址与端口、`trust_proxy`、品牌副标题可在管理页「服务器」修改，视频扩展名、预转码开关、转码时机与空闲时段、覆盖或副本、输出高度在「媒体库」页签修改；只有数据目录、缩略图参数等少数选项需要手工编辑 `config.toml`。管理页保存时会保留文件中的注释与排版。配置文件路径也可以作为第一个参数传入（不支持 `--config` 写法）：

```
/opt/shorts-tube/shortstube /opt/shorts-tube/config.toml
```

路径解析规则：

- 配置文件：第一个参数 → `./config.toml` → 二进制所在目录的 `config.toml`；都不存在时会在该位置自动创建。
- `data_dir`：`server.data_dir`（默认 `data`），相对进程工作目录解析；请从部署目录启动或直接使用绝对路径。
- `web/`：相对二进制所在目录解析。

### 进程守护

项目不再内置 systemd unit，进程守护交给搭建者。supervisor 示例：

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

- `autorestart=unexpected`：管理页「关闭服务」正常退出后保持停止，崩溃时自动拉起。
- 管理页「重启服务」由进程自行重新 exec，不依赖守护进程。
- 使用 systemd 时不要只允许写 `data/`，管理页修改媒体库或监听地址时需要写 `config.toml`。
- 服务账号需要对媒体目录有读权限，对 `data/` 及 `config.toml` 所在目录有写权限。
- 先挂载媒体磁盘再启动。扫描器对空挂载有保护，但正常运行依赖磁盘已挂载。

## 配置

完整说明见 `config.example.toml`。大部分设置直接在管理页修改，无需触碰配置文件：

- 在管理页修改的内容：媒体库、成员、公告、维护模式与文案、开放注册、启动画面、自定义按钮、品牌名称与 logo（保存在数据库与 `data/brand/`）。
- 可在管理页修改并写回 `config.toml` 的内容：监听地址与端口、信任反向代理、品牌副标题（「服务器」页签），视频扩展名、预转码开关、转码时机与空闲时段、覆盖或副本、输出高度（「媒体库」页签）。
- 仍需手工编辑 `config.toml` 的内容：`data_dir`、`thumb_width`、`thumb_workers`、`ass_enabled`。媒体库通过管理页添加时也会写入 `[[libraries]]`；`id` 决定索引、收藏与观看历史的归属，创建后不要修改。
- `allowed_users = []` 表示匿名访客与所有登录用户可见；非空列表仅列表中用户及管理员可见。

## 管理页

点击侧栏底部的「管理服务器」进入，包含 6 个页签：概览、媒体库、成员、公告、自定义按钮、服务器。各页签表单布局一致，每页底部只有一个绿色保存按钮且居左对齐。

- 概览：在线人数、视频/媒体库/成员数量、版本、公告、品牌、扫描状态、运行状态。
- 媒体库：新增、编辑、删除（id 固定）、扫描、重新探测编码、上次扫描结果（含编码探测进度），以及转码队列设置（视频扩展名、预转码开关、转码时机、空闲时段、覆盖或副本、输出高度）。若扫描时媒体库路径缺失或未扫到任何视频，会弹出确认框询问是否将找不到的条目标记为缺失；取消则保留原有索引。
- 成员：新建成员、切换角色、重置密码、删除（不能删除自己或最后一名管理员）。
- 公告：Markdown 内容，在推荐流以底部弹窗显示（每个会话一次）。
- 自定义按钮：类型可为打开链接、Markdown 弹窗、执行浏览器 console 命令；可限制仅管理员可见；显示在侧栏底部。
- 服务器：监听地址与端口、信任反向代理、品牌名/副标题与 logo（自动生成带圆角的 192/512 PWA 图标，可恢复默认）、维护模式与文案、开放注册、启动画面、重启、关闭；本页底部保存按钮一次性提交本页全部修改。

连续点击侧栏品牌 5 次可切换播放调试浮层，该状态不持久化。

## 本地化

`web/` 前端为原生 JavaScript 与 CSS，无需构建步骤。内置中文与 English，默认跟随系统语言，可在侧栏切换。新增语言时在 `web/static/i18n.js` 的 `DICT` 中补充完整词条，并把语言代码加入 `available` 列表。

## 成员使用说明

面向普通成员的操作说明见 [docs/member-guide.md](docs/member-guide.md)（中文），覆盖浏览、播放手势、收藏、足迹、搜索、字幕弹幕、PWA 安装与账号操作。

## 项目结构

```
src/main.rs              启动：读配置、打开索引、定时清理、监听、缩略图 worker
src/config.rs            配置结构与 TOML 读写（保留注释与排版）
src/db.rs                SQLite 索引、用户、会话、收藏、历史、进度、偏好、设置
src/scan.rs              增量扫描（stat 对比、ffprobe 编码探测、空挂载保护）
src/auth.rs              Argon2 密码与会话 cookie
src/state.rs             共享状态、媒体库可见性、限速、在线状态
src/subs.rs              伴随字幕收集（ass/srt/vtt）与 SRT 转 VTT
src/transcode.rs         预转码队列（判定、空闲窗口、worker、覆盖与副本）
src/thumbs.rs            抽帧、失败标记、并发去重
src/routes/mod.rs        路由、中间件、提取器、DTO、Range 流式输出
src/routes/session.rs    会话、登录注册、/api/me、偏好、在线心跳
src/routes/content.rs    推荐流、搜索、目录、收藏/历史分页与删除、观看
src/routes/media.rs      视频流、封面、字幕、播放进度
src/routes/admin.rs      扫描、媒体库、成员、公告、维护、自定义按钮、服务器
src/routes/brand.rs      品牌读取/上传/重置、动态 manifest、品牌资源
web/index.html
web/static/app-core.js   状态、API 封装、侧栏、认证、偏好
web/static/app-player.js 推荐流、播放器、手势、进度条、调试浮层
web/static/app-lists.js  搜索、收藏、足迹、分页、列表编辑
web/static/app-admin.js  管理页各页签
web/static/app-ass.js    ASS 弹幕解析与渲染（多轨）
web/static/app.js        视图切换、公告/维护/自定义按钮、启动流程
web/static/prefs.js      cookie 偏好
web/static/i18n.js       中英文界面翻译
web/static/sw.js         Service Worker（网络优先）
web/static/style.css     黑白扁平样式表
tests/                   接口冒烟测试、浏览器 e2e 测试、转码集成测试
scripts/check.sh         JS 语法检查、cargo test、clippy
docs/member-guide.md     成员使用说明（中文）
.github/workflows/       CI 工作流：检查、测试、release 构建与产物打包
```

## HTTP 接口

认证使用 cookie（`st_session`，HttpOnly，SameSite=Lax，有效期 30 天）或 `Authorization: Bearer <token>`。

```
# 账号与状态
POST /api/register  /api/login  /api/logout  /api/password
GET  /api/me                当前用户、品牌、可见媒体库、偏好、维护状态
GET  /api/libraries         可见媒体库（分区）
GET  /api/prefs             PUT 同步界面偏好
POST /api/presence          登录用户在线心跳（匿名请求被忽略）
GET  /api/announcement

# 运行与内容
GET  /healthz               健康检查（200 JSON：ok/status/maintenance/version）
GET  /api/feed?limit=&cursor=&seed=&library=&folder=   推荐流（游标分页；返回 {videos,seed,next_cursor}；limit 1..60）
GET  /api/folders           目录树与子树计数（SQL 聚合）
GET  /api/category?folder=  某目录及其子目录下的视频
GET  /api/search?q=&limit=&offset=   按标题、目录或媒体库名搜索
GET  /api/media/{id}        单个条目（字幕、转码标记、续播位置）
GET  /api/video/{id}        视频流，支持 Range（含后缀与 416）；条目不在可播放状态时返回 409 JSON
GET  /api/poster/{id}       封面；缺失时按需抽帧
GET  /api/ass/{id}?track=N  指定 ASS 轨道的弹幕原文（默认第一条 ASS）
GET  /api/sub/{id}/{idx}    以 WebVTT 返回 SRT/VTT 字幕（SRT 自动转换；ASS 轨返回 400）
POST /api/progress          保存播放位置 {media_id, position, duration}
POST /api/like  /api/view
GET  /api/likes?limit=&offset=        收藏（分页）
GET  /api/history?limit=&offset=      足迹（分页，含 viewed_at）
POST /api/likes/delete  /api/history/delete

# 管理（需要管理员）
POST /api/admin/scan        开始扫描（?force=1 强制处理缺失；?probe=1 重新探测全部编码）
GET  /api/admin/scan/status
GET  /api/admin/libraries   POST 新增；PUT/DELETE /api/admin/libraries/{id}
GET  /api/admin/users       POST /api/admin/users/create  /delete  /password
PUT  /api/admin/users/role
GET  /api/admin/stats       概览（含在线人数与转码队列计数）
POST /api/admin/transcode/retry  清除转码失败标记并重新排队
GET  /api/admin/settings
PUT  /api/admin/announcement  /api/admin/maintenance  /api/admin/registration  /api/admin/splash
GET  /api/admin/branding    PUT 上传/改名；POST /api/admin/branding/reset
PUT  /api/admin/custom-button
PUT  /api/admin/server      host/port（重启后生效）
POST /api/admin/restart  /api/admin/shutdown
```

## 字幕与弹幕格式

- **ASS（弹幕）**：兼容抖音弹幕格式，支持 `\move` 滚动、`\an7`/`\an8`/`\an2` 定位、`\fs` 字号、`\c`/`\1c`/`\3c` 颜色与 `\N` 换行；渲染为按帧同步的定位元素，无需转码。支持多条 ASS 轨（如 `video.ass` 与 `video.zh.ass`）。
- **SRT / VTT（字幕）**：同名文件及 `video.en.srt`、`video.vtt` 等变体以 WebVTT 提供给原生 `<track>` 元素。
- **轨道切换**：字幕按钮循环：自动（所有 ASS 轨跟随弹幕开关）→ 各轨道 → 关闭。选中 ASS 轨时若弹幕关闭会自动开启。

## 备份与恢复

需要备份两项内容：

1. `config.toml`（媒体库路径、端口、默认值；用户与设置保存在数据库里）。
2. `data/` 目录：`shorts-tube.db`（含 `-wal`/`-shm`）、`data/thumbs/`（封面）与 `data/brand/`（自定义品牌图标）。转换后的文件按设置保存在媒体目录内（副本模式为 `.transcoded.mp4`），不占用 `data/`。

停服状态下直接复制整个 `data/` 目录即可；运行中请用 `sqlite3 data/shorts-tube.db ".backup data/backup.db"` 备份数据库，再与其他目录一起归档。恢复时放回 `data/` 与 `config.toml` 并挂载媒体路径；缺失的缩略图会自动重新生成，转码队列重新扫描后会继续处理。

## 已知限制

- 扫描为手动触发；首次扫描（或重新探测）需要为每个视频运行 ffprobe，比纯元数据扫描慢。
- 缩略图失败会写入 `data/thumbs/{id}.failed` 以避免重复慢尝试；需重试时删除该标记与 `{id}.jpg` 后重新请求封面。
- 预转码需要 ffmpeg 支持 libx264 与 aac；转换是单线程进行的，多个待转码文件会排队。覆盖模式会修改媒体目录中的原文件，请在首次启用前确认备份。
- 界面以媒体库为分区，不提供递归目录分类。

## 许可证

GPL-2.0。见 [LICENSE](LICENSE)。
