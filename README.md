<div align="center">

<img src="web/static/icons/icon.svg" width="104" height="104" alt="shorts-tube">

# shorts-tube

**自托管的短视频服务。** 面向局域网与不便上网的受限环境

<p>
  <a href="https://github.com/hsushjk/shorts-tube/releases/latest"><img src="https://img.shields.io/badge/release-v1.0.0-2ea44f" alt="release"></a>
  <a href="https://github.com/hsushjk/shorts-tube/actions/workflows/build.yml"><img src="https://github.com/hsushjk/shorts-tube/actions/workflows/build.yml/badge.svg" alt="build"></a>
  <img src="https://img.shields.io/badge/license-GPL--2.0-blue" alt="license">
  <img src="https://img.shields.io/badge/rust-1.75%2B-orange" alt="rust">
  <img src="https://img.shields.io/badge/platform-linux%20x86__64-lightgrey" alt="platform">
</p>

<p>
  <a href="#快速开始">快速开始</a> ·
  <a href="#功能">功能</a> ·
  <a href="#截图">截图</a> ·
  <a href="docs/member-guide.md">成员指南</a> ·
  <a href="#管理">管理</a> ·
  <a href="#从源码构建">从源码构建</a>
</p>

</div>

<img width="1902" height="1119" alt="image" src="https://github.com/user-attachments/assets/2df76cfb-2781-474b-80bf-a1381234ebe7" />

![推荐流](docs/screenshots/feed-desktop.png)

## 快速开始

只需要一个二进制、`web/` 目录和 `ffmpeg`。配置文件首次启动时自动生成，其余设置都在网页端完成。

```bash
tar -xzf shorts-tube-v1.0.0-linux-x86_64.tar.gz
cd shorts-tube-v1.0.0
./shortstube
```

打开 `http://<主机>:7879`，注册第一个账号（自动成为管理员），然后在侧栏「管理服务器 → 媒体库」添加媒体目录并扫描即可。默认监听 `0.0.0.0:7879`。

- 发布包：[Releases](https://github.com/hsushjk/shorts-tube/releases/latest)（Linux x86_64）
- 也可以从源码构建，见[从源码构建](#从源码构建)
- 进程守护、配置文件与备份见[部署](#部署)与[配置](#配置)

## 功能

### 用户角度

- **竖屏滑动推荐流**：打开即全屏播放，上滑切换，接近末尾自动预取下一页；带种子的随机排序，每次登录或刷新都是新顺序，同一轮不重复。
- **手势与键盘**：轻点暂停/继续，长按 2 倍速并显示进度冲刺效果，松手恢复；`↓`/`j` 下一个，`↑`/`k` 上一个，空格暂停，`m` 静音，`Esc` 收起浮层。
- **可拖动的进度条**：悬停或拖动时加粗并显示 `当前 / 总时长`，移动端有足够宽的拖动响应区。
- **弹幕与字幕**：自动加载同名 `.ass` 弹幕（滚动、定位、颜色、字号、多轨，自动分配轨道防重叠）与 `.srt`/`.vtt` 字幕；播放器内循环切换「自动 → 各字幕轨 → 关闭」，弹幕另有独立开关与字号。
- **断点续播**：登录用户的进度保存在服务端，匿名访客保存在浏览器；换设备继续播放，片头片尾 2 秒内不记录。
- **搜索、收藏与足迹**：搜索同时匹配标题、分区与目录路径；收藏与足迹分页展示，足迹按天分组并显示时间，支持「管理」模式全选、反选与批量删除。
- **多用户与分区**：未登录可浏览公共分区，登录后按成员权限查看对应分区；管理员在管理页添加成员、调整角色或重置密码。
- **界面个性化**：黑白扁平界面，浅色/深色主题、界面缩放、弹幕字号与开关、静音状态、播放倍速、语言（中文 / English / 跟随系统）即时生效；偏好写入 cookie，登录后同步到服务端。
- **公告与入口**：管理员的 Markdown 公告以弹窗展示（每会话一次，可关闭）；侧栏底部可放置管理员配置的入口（链接、Markdown 弹窗或浏览器指令）。
- **PWA**：可安装为应用，图标、名称与启动画面跟随品牌设置；离线时仍能打开外壳页面。
- **启动画面**：进入时显示品牌 logo 与名称约 1.5 秒，配色跟随主题，可在管理页关闭。

### 搭建者角度

- **单二进制部署**：Rust + axum + SQLite，产物约 10 MB，另加一个 `web/` 目录；除 `ffmpeg` 外无运行时依赖。首次启动自动生成配置，注册首个账号即为管理员，之后的一切都能在网页端完成。
- **索引复用**：媒体索引保存在 SQLite 中，重启后直接复用、毫秒级就绪；扫描手动触发，不会在启动时重扫。
- **两段式扫描**：先按 size 与 mtime 建立索引（只读目录项，约 9,000 个视频数秒完成），再用 ffprobe 记录新增或变更文件的容器、音视频编码与分辨率，已探测过的文件不重复探测；「重新探测编码」可强制刷新。伴随字幕在同一轮扫描中收集。
- **预转码队列**（默认关闭）：扫描时按容器与编码分流，浏览器能直接播放的立即入库，需要转换的进入队列且转换完成前不出现。支持「空闲时段」（服务器时间，可跨夜）或「导入后立即」，清晰度 1080p/720p/480p/360p，可另存副本或覆盖原文件；失败条目可一键重试；改动媒体库或相关设置时暂停转码并重新扫描，已转换的条目不重复处理。
- **按需缩略图**：首次请求封面时抽帧并缓存；失败留下 `.failed` 标记避免反复尝试；后台预热与按需请求之间去重。
- **推荐流实现**：SQLite 内 `st_rank(seed, id)`（带种子的 splitmix64）配合游标分页，过滤、排序、分页都在 SQL 中完成，不把整个媒体库载入内存。
- **安全与运维**：登录（每 IP 每分钟 10 次）与注册（每 IP 5 分钟 5 次）限速，可关闭开放注册；`/api/view` 只记录可见媒体；`/healthz` 返回状态与版本；`trust_proxy` 开启后限速与日志使用 `X-Forwarded-For` 首地址；会话每小时清理；管理页底部可重启或关闭服务。
- **维护模式**：非管理员只看到 logo、品牌名、「维护中」与自定义文案；连击 logo 5 次显示管理员登录入口。
- **在线人数**：仅统计登录用户，每 20 秒心跳，最近 60 秒内有心跳即在线。
- **测试与校验**：`cargo test` 覆盖 Range 解析、字幕转换、随机分页、进度存取与转码分流；`tests/` 含冒烟、浏览器 e2e 与转码集成测试；`scripts/check.sh` 一次跑完 JS 语法检查、单元测试与严格模式 clippy。

## 截图

| 手机 | 侧栏 |
| :---: | :---: |
| <img src="docs/screenshots/feed-mobile.png" width="300" alt="移动端推荐流"> | <img src="docs/screenshots/sidebar-desktop.png" width="620" alt="侧栏与偏好"> |

| 管理 · 概览 | 管理 · 媒体库与转码 |
| :---: | :---: |
| <img src="docs/screenshots/admin-overview.png" width="620" alt="管理概览"> | <img src="docs/screenshots/admin-libraries.png" width="620" alt="媒体库与转码设置"> |

![搜索](docs/screenshots/search.jpg)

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

项目不内置 systemd unit，守护交给搭建者。supervisor 示例：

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

`autorestart=unexpected` 让管理页「关闭服务」正常退出后保持停止、崩溃时自动拉起；「重启服务」由进程自身 re-exec，不依赖守护进程。使用 systemd 时不要只允许写 `data/`，管理页修改媒体库或监听地址需要写 `config.toml`。服务账号需对媒体目录有读权限、对 `data/` 与配置目录有写权限；先挂载媒体磁盘再启动。

## 配置

完整选项见 [`config.example.toml`](config.example.toml)。绝大多数设置可直接在管理页修改：

| 位置 | 内容 |
| --- | --- |
| 管理页 · 服务器 | 监听地址与端口、信任反向代理、品牌名/副标题/logo、维护模式与文案、开放注册、启动画面、重启、关闭 |
| 管理页 · 媒体库 | 媒体目录的增删改与扫描、视频扩展名、预转码开关、转码时机与空闲时段、覆盖或副本、清晰度、队列计数 |
| 管理页 · 成员/公告/自定义按钮 | 成员与角色、Markdown 公告、侧栏自定义入口 |
| `config.toml`（手工） | `data_dir`、`thumb_width`、`thumb_workers`、`ass_enabled` |

管理页保存时会保留文件中的注释与排版。媒体库的 `id` 决定索引、收藏与观看历史的归属，创建后不要修改；`allowed_users = []` 表示匿名与所有登录用户可见，非空列表仅列表中用户及管理员可见。

## 管理

侧栏底部「管理服务器」包含 6 个页签，表单布局一致、每页底部只有一个居左的绿色保存按钮：

- **概览**：在线人数、视频/媒体库/成员数量、版本、公告、品牌、扫描与运行状态。
- **媒体库**：新增/编辑/删除、扫描、重新探测编码、上次扫描结果与编码探测进度、转码队列设置。路径缺失或未扫到文件时弹窗确认是否标记缺失，取消则保留索引。
- **成员**：新建、切换角色、重置密码、删除（不能删除自己或最后一名管理员）。
- **公告**：Markdown 内容，在推荐流以底部弹窗显示。
- **自定义按钮**：打开链接、Markdown 弹窗或执行浏览器 console 命令，可限制仅管理员可见。
- **服务器**：监听地址与端口、信任反向代理、品牌、维护模式、开放注册、启动画面、重启与关闭。

连续点击侧栏品牌 5 次可切换播放调试浮层，该状态不持久化。面向普通成员的操作说明见 [docs/member-guide.md](docs/member-guide.md)。

## 从源码构建

需要 Rust 1.75+ 与 `PATH` 中的 `ffmpeg`。

```bash
cargo build --release
cargo test --release
```

二进制位于 `target/release/shortstube`。GitHub Actions（`.github/workflows/build.yml`）执行 JS 语法检查、严格模式 clippy、单元测试与 release 构建，并上传 `shorts-tube-linux-x86_64.zip`。

本地校验与针对运行中服务的测试：

```bash
scripts/check.sh

BASE=http://127.0.0.1:7879 tests/smoke.sh
ADMIN_USER=admin ADMIN_PASS=secret BASE=http://127.0.0.1:7879 tests/smoke.sh

# 浏览器测试需要先以 --remote-debugging-port=9222 启动 Chromium
BASE=http://127.0.0.1:7879 node tests/e2e.mjs
ADMIN_USER=admin ADMIN_PASS=secret BASE=http://127.0.0.1:7879 node tests/e2e-admin.mjs

# 在 7896 端口启动临时实例，不影响生产数据
tests/transcode.sh
```

<details>
<summary>项目结构</summary>

```
src/main.rs              启动、监听、定时清理、缩略图与转码 worker
src/config.rs            配置结构与 TOML 读写（保留注释与排版）
src/db.rs                SQLite 索引、用户、会话、收藏、历史、进度、偏好、设置
src/scan.rs              增量扫描（stat 对比、ffprobe 编码探测、分流、空挂载保护）
src/auth.rs              Argon2 密码与会话 cookie
src/state.rs             共享状态、媒体库可见性、在线状态
src/subs.rs              伴随字幕收集（ass/srt/vtt）与 SRT 转 VTT
src/transcode.rs         预转码队列（判定、空闲窗口、worker、覆盖与副本）
src/thumbs.rs            抽帧、失败标记、并发去重
src/routes/              路由与中间件（session / content / media / admin / brand）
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
tests/                   冒烟、浏览器 e2e、转码集成测试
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
POST /api/presence          登录用户在线心跳
POST /api/progress          保存播放进度

# 内容
GET  /api/feed?limit=&seed=&cursor=&library=&folder=
GET  /api/search?q=&limit=&offset=    同时匹配标题、分区与目录路径
GET  /api/folders  /api/category?folder=
GET  /api/media/{id}        单个条目（字幕、转码标记、续播位置）
GET  /api/video/{id}        视频流（Range）
GET  /api/poster/{id}       封面（缺失时按需抽帧）
GET  /api/ass/{id}?track=   ASS 弹幕
GET  /api/sub/{id}/{idx}    SRT/VTT 字幕（SRT 转为 WebVTT）
GET  /api/likes  /api/history   收藏与足迹（分页，含 viewed_at）
POST /api/likes/delete  /api/history/delete
GET  /healthz               状态与版本

# 管理（需要管理员）
POST /api/admin/scan        开始扫描（?force=1 强制处理缺失；?probe=1 重新探测全部编码）
GET  /api/admin/scan/status
GET  /api/admin/libraries   POST 新增；PUT/DELETE /api/admin/libraries/{id}
GET  /api/admin/users       POST /api/admin/users/create  /delete  /password
PUT  /api/admin/users/role
GET  /api/admin/stats       概览（含在线人数与转码队列计数）
GET  /api/admin/settings
PUT  /api/admin/announcement  /api/admin/maintenance  /api/admin/registration  /api/admin/splash
GET  /api/admin/branding    PUT 上传/改名；POST /api/admin/branding/reset
PUT  /api/admin/custom-button
PUT  /api/admin/server      host/port/trust_proxy/extensions/转码设置（重启后生效）
POST /api/admin/transcode/retry  清除失败标记并重新排队
POST /api/admin/restart  /api/admin/shutdown
```

</details>

## 备份与恢复

停服时直接复制整个 `data/` 目录即可。运行中建议用 SQLite 在线备份，再与其他目录一起归档：

```bash
sqlite3 data/shorts-tube.db ".backup data/backup.db"
```

恢复时放回 `data/` 与 `config.toml` 并挂载媒体路径；缩略图缺失会自动重新生成，转码队列在重新扫描后继续处理。转码产物位于 `data/transcode/`，可以不入备份。

## 已知限制

- 浏览器兼容性依赖原生 `<video>`：H.264/VP8/VP9/AV1 可直接播放，其他编码需开启预转码。
- 预转码为单线程排队；覆盖模式会修改媒体目录中的文件，首次启用前请确认有备份。
- 服务使用 SQLite 单文件数据库，适合单机与中小规模媒体库。

## 许可

[GPL-2.0](LICENSE)。项目与 Emby、Jellyfin、抖音等无关联。
