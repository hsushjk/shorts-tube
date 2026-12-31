# 配置来源与优先级

本项目只有 **两个** 持久化配置位置，任何设置都属于其中之一，不存在第三处：

| 存储 | 文件/位置 | 内容 | 谁改 |
| --- | --- | --- | --- |
| 配置文件 | `config.toml` | `[server]`（host/port/data_dir/trust_proxy）、`[media]`（扩展名、缩略图宽度与并发、转码清晰度/覆盖、自动扫描开关与时段、日志上限）、`[logging]`（日志落盘开关/目录/文件大小与保留数）、`[[libraries]]`、`[branding]` 默认值 | 手工编辑，或管理页「服务器 / 媒体库」保存时**原子写回**（保留注释与排版） |
| 数据库 | `data/shorts-tube.db` 的 `settings` 表 | `brand_name`、`brand_version`、`announcement`、`maintenance`、`maintenance_text`、`registration_open`、`splash`、自定义按钮等运营开关 | 只能在管理页修改 |

## 优先级（唯一权威定义）

1. **同名项：数据库 `settings` 覆盖 `config.toml`。** 典型例子是品牌名：`src/routes/brand.rs` 的 `effective_brand()` 先读 `settings.brand_name`，为空才回落到 `cfg.branding.name`。品牌图标同理——`data/brand/icon-512.png` 存在就用它，否则用 `config.toml` 的 `branding.logo`，再否则用内置 `icon.svg`。
2. **`[server]` / `[media]` / `[[libraries]]` 只来自 `config.toml`。** 管理页保存这些项时会改写 `config.toml` 本身，因此不存在两份真相；`host`/`port` 改动需要重启才生效（管理页会提示 `restart_required`）。
3. **`data_dir` 只在 `config.toml` 里**，管理页不提供修改——它决定数据库、缩略图、品牌资源的位置，运行时不可变更。

## 常见混淆点

- 在管理页改了品牌名 → 写进 `settings` 表，`config.toml` 里的 `[branding] name` 不再生效（但仍是最初的默认值，删库后会回落）。
- 手工把 `config.toml` 的 `[media]` 改了 → 立即生效于下次扫描；管理页再次保存会以表单值覆盖你在文件里的改动。
- 想把某项彻底恢复默认：品牌类在管理页点「恢复默认」（同时删除 `data/brand/` 下的自定义图标）；`config.toml` 类直接改文件。

## 新增设置的规则

- 需要**重启**才能生效、且属于进程级（监听地址、目录、并发数）→ 放 `config.toml`。
- 需要在**运行中立刻生效**、且随用户操作频繁变化（公告、维护开关、品牌名）→ 放 `settings` 表。
- 不要在 `config.toml` 与 `settings` 表里同时定义同一个语义的键；如果确实需要「文件默认值 + 数据库覆盖」，必须在 `src/routes/brand.rs` 这类解析函数里集中实现，并在此文档登记优先级。

## 日志落盘（`[logging]`，默认关闭）

| 键 | 默认 | 说明 |
| --- | --- | --- |
| `enabled` | `false` | `true` 时任务日志与活动日志同时写入磁盘；`false` 仅保存在内存环形缓冲（默认 500 条） |
| `dir` | `"logs"` | 相对 `data_dir` 的子目录；不允许绝对路径或 `..` |
| `max_file_bytes` | `2097152` | 单个文件大小上限（4 KiB–1 GiB），超过即轮转 |
| `max_files` | `5` | 每类日志保留的文件数（当前文件 + 历史备份，1–50） |

文件为 `data/<dir>/pipeline.log` 与 `data/<dir>/activity.log`，每行一条 JSON（字段同管理页日志接口）。写入由独立线程异步完成，队列满或磁盘异常时丢弃该条并计数，不阻塞请求；开启时启动会回读最近的记录。管理页「媒体库 → 日志落盘」开关（随全局保存生效，立即热切换），不写敏感令牌或 Cookie。
