
const DICT = {
  en: {
    /* Common */
    "搜索": "Search",
    "返回": "Back",
    "关闭": "Off",
    "开启": "On",
    "关闭弹窗": "Close",
    "语言": "Language",
    "主题": "Theme",
    "浅色": "Light",
    "深色": "Dark",
    "跟随系统": "System",
    "无痕": "Incognito",
    "缩放": "Zoom",
    "小": "Small",
    "标准": "Standard",
    "大": "Large",
    "调试": "Debug",
    "中文": "中文",
    "足迹": "History",
    "收藏": "Favorites",
    "未登录": "Not signed in",
    "登录后同步收藏与足迹": "Sign in to sync favorites and history",
    "登录": "Sign in",
    "注册": "Sign up",
    "用户名": "Username",
    "密码": "Password",
    "退出登录": "Sign out",
    "管理员": "Administrator",
    "系统": "System",
    "访客": "Guest",
    "管理服务器": "Manage server",
    "早上好": "Good morning",
    "中午好": "Good afternoon",
    "下午好": "Good afternoon",
    "晚上好": "Good evening",
    "晚安": "Good night",
    "更多": "More",
    "下载": "Download",
    "弹幕": "Danmaku",
    "倍速": "Speed",
    "静音": "Mute",
    "声音": "Sound",
    "循环播放": "Loop",
    "沉浸模式": "Immersive mode",
    "已开启沉浸模式": "Immersive mode on",
    "已关闭沉浸模式": "Immersive mode off",
    "侧栏": "Sidebar",
    "搜索视频": "Search videos",
    "管理": "Manage",
    "全选": "Select all",
    "反选": "Invert",
    "删除": "Delete",
    "完成": "Done",
    "上一页": "Previous",
    "下一页": "Next",
    "今天": "Today",
    "昨天": "Yesterday",
    "更早": "Earlier",
    "暂无公告。": "No announcement.",
    "提示": "Notice",

    /* Search / lists */
    "输入关键词，匹配标题和分类路径。": "Type a keyword to match titles and category paths.",
    "搜索中…": "Searching…",
    "搜索失败": "Search failed",
    "清空搜索记录": "Clear search history",
    "搜索记录": "Search history",
    "登录后才能查看。": "Sign in to view.",
    "登录后才能收藏": "Sign in to favorite",
    "媒体库里还没有视频。": "No videos in the library yet.",
    "媒体库里还没有视频。<br>在管理页里点「扫描媒体库」建立索引。": "No videos in the library yet.<br>Click “Scan library” on the admin page to build the index.",
    "这个分类下没有视频。": "No videos in this category.",
    "还没有收藏的视频。": "No favorites yet.",
    "还没有观看记录。": "No watch history yet.",

    /* Messages */
    "开始下载": "Download started",
    "弹幕已开启": "Danmaku on",
    "弹幕已关闭": "Danmaku off",
    "已登录": "Signed in",
    "已注册": "Account created",
    "已退出登录": "Signed out",
    "登录失败": "Sign-in failed",
    "请输入用户名和密码": "Enter username and password",
    "该账号没有管理权限": "This account has no admin permission",
    "已以管理员身份登录": "Signed in as administrator",
    "执行失败：{msg}": "Failed to run: {msg}",
    "已执行": "Executed",

    /* Maintenance page */
    "维护中": "Under maintenance",
    "服务器正在维护，请稍后再试。": "The server is under maintenance. Please try again later.",
    "管理员登录": "Admin sign in",
    "管理员用户名": "Admin username",
    "管理员登录后可以进入管理页面。": "After signing in as administrator you can open the admin page.",

    /* Admin - tabs and overview */
    "概览": "Overview",
    "问题文件": "Problem files",
    "探测失败": "Probe failed",
    "文件缺失": "Missing file",
    "等待处理": "Waiting",
    "没有该类问题。": "No items of this kind.",
    "无法读取编码": "Unreadable codec info",
    "文件不存在": "File missing",
    "列出流水线无法自动处理的条目。点“重新扫描”会重试探测与转码失败项；文件缺失项在文件恢复后会自动回填。": "Lists entries the pipeline cannot finish on its own. Re-scan retries probe and transcode failures; missing files return automatically once the file is back.",
    "媒体库": "Libraries",
    "成员": "Users",
    "公告": "Announcement",
    "维护": "Maintenance",
    "品牌": "Branding",
    "自定义按钮": "Custom button",
    "服务器": "Server",
    "加载中…": "Loading…",
    "加载失败": "Failed to load",
    "在线人数": "Online",
    "视频": "Videos",
    "版本": "Version",
    "正常服务": "Online",
    "正常运行": "Online",
    "名称": "Name",
    "图标": "Icon",
    "（默认）": "(default)",
    "默认": "Default",
    "自定义": "Custom",
    "运行": "Runtime",
    "监听地址": "Listen address",
    "数据目录": "Data directory",
    "配置文件": "Config file",
    "封面生成": "Cover generation",
    "待转码": "To transcode",
    "待生成封面": "Pending covers",
    "缩略图宽度": "Thumbnail width",
    "缩略图并发": "Thumbnail workers",
    "媒体设置": "Media settings",
    "封面宽度（像素），范围 120-1920；高度按比例。": "Cover width in pixels (120-1920); height scales proportionally.",
    "即使没有扫到文件也标记缺失（确认磁盘已挂载时使用）。": "Mark entries missing even when nothing was found (use when the disk is known to be mounted).",
    "重置全部封面状态并清除失败标记后重新生成。": "Reset all cover states, clear failure markers, and regenerate.",
    "任务已创建": "Task created",
    "全部": "All",
    "读取中…": "Loading…",
    "扫描状态": "Scan status",
    "监听主机": "Host",
    "端口": "Port",
    "保存": "Save",
    "未保存": "Unsaved",
    "有未保存的更改，确定离开管理页面吗？": "Unsaved changes. Leave the admin page anyway?",
    "有未保存的更改，确定离开？": "Unsaved changes. Leave anyway?",
    "媒体库已添加，可点击「扫描媒体库」建立索引": "Library added; click Scan library to build its index",
    "已保存": "Saved",
    "字幕": "Subtitles",
    "关闭字幕": "Subtitles off",
    "字幕：自动": "Subtitles: auto",
    "字幕：自动（按文件最大）": "Subtitles: auto (largest file)",
    "转码中…": "Transcoding…",
    "转码失败": "Transcode failed",
    "转码失败，点击重试": "Transcode failed, click to retry",
    "信任反向代理": "Trust reverse proxy",
    "放在 Nginx、Caddy 等反向代理之后时开启，用于从 X-Forwarded-For 取真实客户端 IP。": "Enable when running behind a reverse proxy such as Nginx or Caddy to read the client IP from X-Forwarded-For.",
    "视频扩展名": "Video extensions",
    "扫描时识别的扩展名，逗号分隔。": "Extensions detected while scanning, comma separated.",
    "服务器时间；开始晚于结束表示跨夜，例如 23:00 至 06:00。": "Server time; a start later than the end wraps over midnight, for example 23:00 to 06:00.",
    "低于该清晰度的视频保持原样，不会被放大。": "Videos below this quality stay as they are and are never upscaled.",
    "启动画面显示 logo 与品牌名称，跟随用户界面主题。": "The splash screen shows the logo and brand name and follows the interface theme.",
    "服务控制": "Service control",
    "重启会短暂中断服务并自动恢复；关闭后服务停止，需要在服务器主机上重新启动。": "Restarting briefly interrupts the service and recovers automatically; shutting down stops it until it is started again on the host.",
    "扫描与转码": "Scanning and transcoding",
    "输出高度（像素），宽度按比例缩放；仅在开启按需转码时生效。": "Output height in pixels with width scaled proportionally; only applies when on-demand transcoding is enabled.",
    "副标题": "Tagline",
    "显示在侧栏品牌名称下方，可留空。": "Shown below the brand name in the sidebar; may be left empty.",
    "至少保留一个扩展名": "Keep at least one extension",
    "扩展名不合法（最多 50 个，每个不超过 10 个字符）": "Invalid extension list (at most 50 entries, each up to 10 characters)",
    "副标题过长（最多 120 字）": "Tagline is too long (max 120 characters)",
    "重试失败，请稍后再试": "Retry failed, please try again later",
    "空闲时段只在下面的时间窗内转换；导入后立即则每次扫描后马上开始。": "Idle window converts only inside the time range below; Immediate after import starts right after each scan.",
    "本地时间；开始晚于结束表示跨夜，例如 23:00 至 06:00。": "Local time; a start later than the end wraps over midnight, for example 23:00 to 06:00.",
    "另存副本": "Keep a copy",
    "覆盖原文件": "Replace original",
    "另存副本写入同目录的 .transcoded.mp4 并保留原文件；覆盖会删除或替换原文件。": "Keep a copy writes a .transcoded.mp4 next to the source and keeps the original; Replace original deletes or overwrites it.",
    "输出高度": "Output height",
    "像素；宽度按比例缩放，不会放大小于该高度的视频。": "Pixels; width scales proportionally and smaller videos are not upscaled.",
    "重试失败": "Retry failed",
    "时间需为 HH:MM 格式": "Time must use the HH:MM format",
    "转码模式不合法": "Invalid transcoding mode",
    "该视频正在转码，完成后可播放": "This video is being converted and will be playable when it finishes",
    "至": "to",
    "请求参数不合法": "Invalid request parameters",
    "请求体格式不正确": "Invalid request body",
    "配置信息": "Configuration",

    /* Admin - libraries */
"重新探测编码": "Rescan codecs",
"扫描中": "Scanning",
    "添加媒体库": "Add library",
    "还没有媒体库。": "No libraries yet.",
    "名称和路径不能为空": "Name and path are required",
    "显示为分类名": "Shown as category name",
    "这个名字会作为分类名显示在用户端。": "This name is shown to users as the category name.",
    "目录": "Folder",
    "服务器上的绝对路径，保存后自动扫描。": "Absolute path on the server. Scanned automatically after saving.",
    "可见用户": "Visible to",
    "留空 = 所有用户可见": "Empty = visible to all users",
    "逗号分隔用户名，管理员始终可见。": "Comma-separated usernames; administrators always have access.",
    "编辑": "Edit",
    "保存修改": "Save changes",
    "添加": "Add",
    "取消": "Cancel",
    "（路径不存在）": "(path not found)",
    "所有用户可见": "Visible to all users",
    "仅": "Visible to",
    "可见": "only",
    "媒体库已更新": "Library updated",
    "媒体库已添加": "Library added",
    "媒体库已删除": "Library deleted",
    "保存失败": "Save failed",
    "删除失败": "Delete failed",
    "编辑媒体库": "Edit library",
    "扫描中…": "Scanning…",

    /* Admin - users */
    "当前账号": "Current account",
    "设为成员": "Make member",
    "设为管理员": "Make admin",
    "重置密码": "Reset password",
    "添加成员": "Add user",
    "2-24 个字符": "2-24 characters",
    "至少 6 位": "At least 6 characters",
    "角色": "Role",
    "创建成员": "Create user",
    "成员已创建": "User created",
    "用户已删除": "User deleted",
    "密码已重置": "Password reset",
    "密码至少 6 位": "Password must be at least 6 characters",
    "用户名不能为空，密码至少 6 位": "Username is required and password must be at least 6 characters",
    "暂无成员。": "No users yet.",

    /* Admin - announcement */
    "内容": "Content",
    "保存公告": "Save announcement",
    "公告已保存": "Announcement saved",
    "公告已清除": "Announcement cleared",
    "留空则无公告。支持 HTML，例如：服务器将在今晚 <b>23:00</b> 维护。<br>预计持续 30 分钟。": "Empty = no announcement. HTML is supported, e.g. The server will be maintained tonight at <b>23:00</b>.<br>Expected to last 30 minutes.",
    "以弹窗形式显示在推荐页（每个会话首次打开时显示一次，可关闭）。支持 <br>、<b>、<i>、<u>、<p>、<ul>/<li>、<a href> 等常用标签；脚本与样式会被过滤。": "Shown as a pop-up on the feed page (once per session, closable). Common HTML tags are supported: <br>, <b>, <i>, <u>, <p>, <ul>/<li>, <a href>…; scripts and styles are stripped.",

    /* Admin - maintenance */
    "维护模式": "Maintenance mode",
    "当前状态": "Status",
    "维护中（仅管理员可访问）": "Maintenance (administrators only)",
    "正常服务中": "Online",
    "关闭维护": "Disable maintenance",
    "开启维护": "Enable maintenance",
    "维护文案": "Maintenance message",
    "显示在维护页；留空使用默认文案。": "Shown on the maintenance page; empty uses the default text.",
    "例如：系统维护中，预计 30 分钟后恢复。": "e.g. The system is under maintenance and will be back in 30 minutes.",
    "保存文案": "Save message",
    "维护文案已保存": "Maintenance message saved",
    "已开启维护模式": "Maintenance mode enabled",
    "已关闭维护模式": "Maintenance mode disabled",
    "开启后，普通用户只能看到维护页（logo + 品牌 + 维护中 + 文案），无法播放、搜索或登录。管理员不受影响。在维护页连击 logo 5 次可弹出管理员登录入口。": "When enabled, regular users only see the maintenance page (logo + brand + maintenance + message) and cannot play, search or sign in. Administrators are unaffected. Tap the logo 5 times on the maintenance page to reveal the admin sign-in.",

    /* Admin - branding */
    "保存品牌": "Save branding",
    "品牌已保存": "Branding saved",
    "清空名称恢复默认。": "Clear the name to restore the default.",
    "上传图片会生成 192/512 的 PWA 图标与页面图标（最大 4MB）。": "Uploading an image generates 192/512 PWA icons and page icons (max 4 MB).",      "上传图片会生成 192/512 的 PWA 图标与页面图标（自动加圆角，最大 4MB）。": "Uploading an image generates 192/512 PWA icons and page icons (rounded corners applied, max 4 MB).",
    "预览": "Preview",
    "图片太大（最大 4MB）": "Image too large (max 4 MB)",

    /* Admin - custom button */
    "按钮文字": "Button label",
    "例如：使用说明": "e.g. Help",
    "动作": "Action",
    "打开链接": "Open link",
    "弹出 Markdown 窗口": "Open Markdown pop-up",
    "执行 JavaScript": "Run JavaScript",
    "链接在新标签页打开；Markdown 渲染在弹窗中；JavaScript 在浏览器中执行（谨慎使用）。": "Links open in a new tab; Markdown renders in a pop-up; JavaScript runs in the browser (use with caution).",
    "状态": "Enabled",
    "仅管理员可见": "Administrators only",
    "否": "No",
    "是": "Yes",
    "按钮显示在侧边栏底部，默认关闭。": "The button appears at the bottom of the sidebar; disabled by default.",
    "自定义按钮已保存": "Custom button saved",
    "https://example.com 或 /static/page.html": "https://example.com or /static/page.html",
    "在弹窗中渲染的 Markdown 文本，例如：\n# 使用说明\n- 第一条\n- 第二条": "Markdown text to render in the pop-up, e.g.\n# Help\n- First item\n- Second item",
    "在浏览器中执行的 JavaScript 代码，例如：\nconsole.log('hello')": "JavaScript to run in the browser, e.g.\nconsole.log('hello')",

    /* Pipeline / idle auto-scan */

    "任务": "Tasks",
    "任务日志上限": "Task log limit",
    "任务完成": "Task finished",
    "扫描": "Scan",
    "编码": "Probe",
    "当前任务": "Current task",
    "日志": "Logs",
    "媒体库日志": "Library logs",
    "活动": "Activity",
    "暂无记录。": "No records yet.",
                      "日志条数需在 1-5000 之间": "Log limit must be between 1 and 5000",
    "自动化工作执行中，期间可能会带来卡顿": "Automation is running and may cause lag while it works",
    "扫描媒体库": "Scan library",
    "已开始扫描媒体库": "Library scan started",
    "正在扫描中，请稍候": "A scan is already running, please wait",
    "预处理": "Pre-processing",
    "自动扫描": "Auto scan",
    "手动扫描": "Manual scan",
    "空闲": "Idle",
    "待处理": "Pending",
    "转码": "Transcode",
    "封面": "Covers",
    "新增": "Added",
    "更新": "Updated",
    "移除": "Removed",
    "扫描会依次完成：检测编码 → 如有需要则转码 → 抓取封面 → 发布到播出列表；完成前视频不会出现在用户端。空闲时段且无人在线时也会自动执行同一流程。": "A scan runs in order: codec probe → transcode if needed → cover → publish to the feed. Videos stay hidden from users until everything finishes. The same flow runs automatically inside the idle window while nobody is online.",
    "媒体与预处理设置": "Media and pre-processing settings",
    "转码清晰度": "Transcode quality",
    "浏览器不能直接播放的编码会被转成 H.264/AAC；低于该清晰度的视频不会被放大。": "Codecs the browser cannot play are converted to H.264/AAC; videos below this quality are not upscaled.",
    "生成封面的并发 ffmpeg 数量，1-8。": "Concurrent ffmpeg workers for cover generation (1-8).",
    "自动扫描时段": "Auto-scan window",
    "服务器时间；开始晚于结束表示跨夜。仅当该时段内无人在线（不包括管理页）时，才自动执行。": "Server time; a start later than the end wraps over midnight. Runs automatically only inside this window while nobody (admin page excluded) is online.",
    "转码高度需在 144-2160 之间": "Transcode height must be between 144 and 2160",
    "缩略图并发数需在 1-8 之间": "Thumbnail workers must be between 1 and 8",
    /* Admin - server / scan */
    "保存到 config.toml，重启服务后生效。": "Saved to config.toml; takes effect after restart.",
    "已保存，重启服务后生效": "Saved. Takes effect after restart.",
    /* Account / registration */
    "修改密码": "Change password",
    "请输入原密码": "Enter your current password",
    "请输入新密码（至少 6 位）": "Enter a new password (at least 6 characters)",
    "密码已修改": "Password changed",
    "修改失败": "Update failed",
    "原密码不正确": "Current password is incorrect",
    "新密码不能少于 6 位": "New password must be at least 6 characters",
    "当前未开放注册": "Registration is currently closed",
    "已开放注册": "Registration opened",
    "启动画面": "Splash screen",
    "已开启（进入时显示约 1 秒）": "Enabled (shown for about 1 second on entry)",
    "已关闭": "Disabled",
    "关闭启动画面": "Disable splash screen",
    "开启启动画面": "Enable splash screen",
    "启动画面显示 logo 与品牌名称约 1 秒，颜色跟随用户界面主题。": "The splash screen shows the logo and brand name for about one second and follows the active interface theme.",
    "已开启启动画面": "Splash screen enabled",
    "已关闭启动画面": "Splash screen disabled",
    "已关闭注册": "Registration closed",
    "已关闭注册（仅管理员可创建成员）": "Registration closed (only administrators can add members)",
    "开放注册": "Open registration",
    "关闭注册": "Close registration",
    "请求过于频繁，请稍后再试": "Too many requests. Please try again later.",
    "请填写有效的主机和端口": "Enter a valid host and port",
    "启动失败": "Failed to start",
    "正在扫描": "Scanning",
    "扫描完成": "Scan complete",
    "需要管理员权限": "Administrator permission required",
    "请先登录": "Please sign in",
    "登录后才能打开管理页": "Sign in to open the admin page",
    "链接无效": "Invalid link",
    "路径不存在或不是目录": "Folder does not exist or is not a directory",
    "媒体库不存在": "Library not found",
    "名称不能为空且不超过 40 字": "Name is required and must be at most 40 characters",
    "视频不存在": "Video not found",
    "图片解码失败": "Failed to decode image",
    "用户不存在": "User not found",
    "用户名已存在": "Username already exists",
    "至少要保留一名管理员": "At least one administrator must remain",
    "主机不能为空": "Host must not be empty",
    "不能删除自己": "You cannot delete yourself",
    "不能修改自己的角色": "You cannot change your own role",
    "服务器维护中，请稍后再试": "The server is under maintenance. Please try again later.",
    "按钮类型不合法": "Invalid button type",
    "按钮内容过长（最大 50000 字）": "Button content is too long (max 50000 characters)",
    "请填写按钮名称": "Enter a button label",
    "链接必须以 http://、https:// 或 / 开头": "The link must start with http://, https:// or /",
    "刷新失败": "Refresh failed",
    "无痕浏览": "Incognito browsing",
    "界面缩放": "UI scale",
    "弹幕字号": "Danmaku size",
    "分区": "Section",
    "分区：": "Section: ",
    "这个分区下没有视频。": "No videos in this section.",
    "输入关键词，匹配标题、分区或目录路径。": "Type a keyword to match title, section or folder path.",
    "显示为分区名": "Shown as section name",
    "这个名字会作为分区名显示在用户端。": "This name is shown to users as the section name.",
    "无法识别的图片": "Unrecognized image",
    "确认恢复默认图标？": "Reset to the default icon?",
    "恢复默认图标": "Reset default icon",
    "已恢复默认图标": "Default icon restored",
    "确认重启服务？": "Restart the service?",
    "确认关闭服务？": "Stop the service?",
    "重启服务": "Restart service",
    "关闭服务": "Stop service",
    "正在重启…": "Restarting…",
    "服务已重启": "Service restarted",
    "重启失败，请检查服务日志": "Restart failed. Check the service logs.",
    "服务已关闭": "Service stopped",
    "服务已关闭，可在服务器主机上重新启动。": "Service stopped. You can start it again on the server host.",
    "调试已开启": "Debug enabled",
    "调试已关闭": "Debug disabled",
    "留空则无公告。支持 Markdown，例如：**今晚 23:00** 维护，预计持续 30 分钟。": "Empty = no announcement. Supports Markdown, e.g.: **maintenance tonight at 23:00**, lasting 30 minutes.",
    "以弹窗形式显示在推荐页（每个会话首次打开时显示一次，可关闭）。支持 Markdown 语法（标题、列表、粗体、链接、代码等）。": "Shown as a popup on the feed page (once per session, closable). Supports Markdown (headings, lists, bold, links, code, etc.).",
    "名称过长（最多 40 字）": "Name too long (max 40 characters)",
    "图片数据格式错误": "Invalid image data",
    "只支持图片文件": "Only image files are supported",
    "无权访问": "Access denied",
    "偏好格式错误": "Invalid preferences format",
    "没有弹幕文件": "No danmaku file",
    "字幕轨道不存在": "Subtitle track not found",
    "该轨道不是 ASS 弹幕": "This track is not an ASS danmaku file",
    "该轨道不是 SRT/VTT 字幕": "This track is not an SRT/VTT subtitle",
    "字幕文件不存在": "Subtitle file not found",
    "该路径已在媒体库中": "This path is already in a library",
    "该路径已在其他媒体库中": "This path is already in another library",
    "用户名长度需为 2-24 字": "Username must be 2-24 characters",
    "角色不合法": "Invalid role",
    "端口不合法": "Invalid port",
    "正在转码，请稍候": "Transcoding, please wait",
    "正在转码或转码队列已满，请稍候": "Transcoding or transcode queue full, please wait",
    "扫描完成，但媒体库「{names}」没有扫到任何视频（可能是磁盘未挂载或目录为空）。已保留原有索引。仍要把这些库里找不到的视频标记为缺失吗？": "Scan finished, but libraries \"{names}\" had no videos found (the disk may be unmounted or the folder is empty). The existing index was kept. Mark videos that were not found in these libraries as missing?",
  },
};

/* Message catalogue for server-sent keys (logs, activity, pipeline progress).
   The server sends `{key, args, msg}`; `tpl()` renders English from here and falls back to msg. */
const KEYS_EN = {
  "log.run.start.auto": "Started automatic library scan (run {0})",
  "log.run.start.manual": "Started manual library scan (run {0})",
  "log.scan.start": "Scanning library \u201c{0}\u201d: {1}",
  "log.scan.done": "Scan of \u201c{0}\u201d finished: added {1} \u00b7 updated {2} \u00b7 removed {3} \u00b7 errors {4}",
  "log.scan.cancelled": "Scan cancelled",
  "log.scan.failed": "Scan failed: {0}",
  "log.probe.need": "Library \u201c{0}\u201d has {1} file(s) to probe",
  "log.probe.fail": "Cannot probe codecs: {0}",
  "log.probe.progress": "Probing codecs {0}/{1}",
  "log.transcode.need": "{0} file(s) need transcoding",
  "log.transcode.done": "Transcoded {0}/{1}: {2}",
  "log.transcode.fail": "Transcode failed: {0} ({1})",
  "log.cover.start": "{0} cover(s) to generate (width {1}px \u00b7 {2} workers)",
  "log.cover.done": "Cover {0}/{1}: {2}",
  "log.cover.publish_fail": "Cover generated but publishing failed: {0} ({1})",
  "log.cover.fail": "Cover generation failed (stays hidden): {0}",
  "log.pipeline.done": "Done: scanned {0} \u00b7 probed {1}/{2} \u00b7 transcoded {3}/{4} \u00b7 covers {5}/{6} \u00b7 added {7} \u00b7 updated {8} \u00b7 removed {9}",
  "phase.begin": "Starting scan",
  "phase.scan.all": "Scanning libraries ({0} total)",
  "phase.scan.lib": "Scanning library: {0}",
  "phase.scan.progress": "Scanning {0}/{1}",
  "phase.probe.lib": "Probing codecs: {0}",
  "phase.probe.progress": "Probing codecs {0}/{1}",
  "phase.transcode": "Transcoding {0} \u00b7 {1}",
  "phase.cover": "Generating covers and publishing ({0})",
  "phase.cover.progress": "Generating covers and publishing {0}/{1}",
  "phase.done": "Done: scanned {0} \u00b7 probed {1}/{2} \u00b7 transcoded {3}/{4} \u00b7 covers {5}/{6} \u00b7 added {7} \u00b7 updated {8} \u00b7 removed {9}",
  "phase.failed": "Failed: {0}",
  "phase.cancelled": "Cancelled",
  "act.login": "Signed in",
  "act.login_fail": "Sign-in failed: {0}",
  "act.register": "Registered and signed in",
  "act.password": "Changed password",
  "act.logout": "Signed out",
  "act.like": "Liked \u201c{0}\u201d",
  "act.unlike": "Unliked \u201c{0}\u201d",
  "act.play": "Played \u201c{0}\u201d",
  "act.scan.trigger": "Triggered \u201cScan libraries\u201d",
  "act.scan.dup": "Clicked \u201cScan libraries\u201d again: already running",
  "act.scan.failed": "Scan failed: {0}",
  "act.scan.done.auto": "Automatic scan finished \u2014 " + "scanned {0} \u00b7 probed {1}/{2} \u00b7 transcoded {3}/{4} \u00b7 covers {5}/{6} \u00b7 added {7} \u00b7 updated {8} \u00b7 removed {9}",
  "act.scan.done.manual": "Manual scan finished \u2014 " + "scanned {0} \u00b7 probed {1}/{2} \u00b7 transcoded {3}/{4} \u00b7 covers {5}/{6} \u00b7 added {7} \u00b7 updated {8} \u00b7 removed {9}",
  "act.lib.add": "Added library \u201c{0}\u201d",
  "act.lib.update": "Updated library \u201c{0}\u201d",
  "act.lib.delete": "Deleted library \u201c{0}\u201d",
  "act.user.create": "Created member \u201c{0}\u201d",
  "act.user.reset": "Reset member password (user {0})",
  "act.user.role": "Changed member role (user {0} \u2192 {1})",
  "act.settings.save": "Changed server/library settings",
  "act.server.restart": "Restarted service",
  "act.server.stop": "Stopped service",
};

/**
 * The single English lookup path used by every caller.
 *
 * Two catalogues exist on purpose, not by accident:
 *   - `KEYS_EN` is for text the server sends as a semantic key + args (logs, activity, pipeline);
 *   - `DICT.en` is for UI copy that predates keys and uses the Chinese string as its key.
 * `lookupEn` consults both in one place, then the dynamic `RULES`. Nothing else may read the
 * dictionaries directly — add new entries to the right catalogue and call `t()` / `tpl()`.
 */
function lookupEn(key, fallback) {
  const probe = key || fallback || "";
  for (const dict of [KEYS_EN, DICT.en || {}]) {
    if (probe && Object.prototype.hasOwnProperty.call(dict, probe)) return dict[probe];
  }
  if (fallback && key && fallback !== key) {
    for (const dict of [KEYS_EN, DICT.en || {}]) {
      if (Object.prototype.hasOwnProperty.call(dict, fallback)) return dict[fallback];
    }
  }
  for (const [re, fn] of RULES) {
    const m = probe.match(re);
    if (m) return fn(m);
  }
  return null;
}

/** Renders a server message: prefers the English catalogue, falls back to the server text. */
export function tpl(key, args, fallback) {
  const text = fallback || key || "";
  if (!key) return text;
  if (currentLang() === "zh") return text;
  let out = lookupEn(key, fallback);
  if (out == null) return text;
  (args || []).forEach((a, i) => { out = out.split("{" + i + "}").join(String(a)); });
  return out;
}

/* Dynamic text rules (regex -> replacement) for text nodes containing numbers or names. */
const RULES = [
  [/^第 (\d+) \/ (\d+) 页$/, (m) => `Page ${m[1]} / ${m[2]}`],
  [/^字幕：(.+)$/, (m) => `Subtitles: ${m[1]}`],
  [/^扫描中 (\d+) 条 · 新增 (\d+) · 更新 (\d+) · 移除 (\d+)$/, (m) => `Scanning ${m[1]} · added ${m[2]} · updated ${m[3]} · removed ${m[4]}`],
  [/^扫描中 (\d+) 条 · 新增 (\d+) · 更新 (\d+) · 移除 (\d+) · 错误 (\d+)$/, (m) => `Scanning ${m[1]} · added ${m[2]} · updated ${m[3]} · removed ${m[4]} · errors ${m[5]}`],
  [/^完成：新增 (\d+) · 更新 (\d+) · 移除 (\d+)$/, (m) => `Done: added ${m[1]} · updated ${m[2]} · removed ${m[3]}`],
  [/^(\d+) 个视频$/, (m) => `${m[1]} videos`],
  [/^正在生成 (\d+) 个 · 未就绪 (\d+)$/, (m) => `Generating ${m[1]} · not ready ${m[2]}`],
  [/^空闲 · 未就绪 (\d+)$/, (m) => `Idle · not ready ${m[1]}`],
  [/^状态读取失败：(.*)$/, (m) => `Failed to read status: ${translateStr(m[1])}`],
  [/^(\d+) \/ (\d+)$/, (m) => `${m[1]} / ${m[2]}`],
  [/^信息 (\d+) \/ 警告 (\d+) \/ 错误 (\d+)$/, (m) => `info ${m[1]} / warning ${m[2]} / error ${m[3]}`],
  [/^写入配置失败：(.*)$/, (m) => `Failed to write config: ${m[1]}`],
  [/^删除\((\d+)\)$/, (m) => `Delete (${m[1]})`],
  [/^已删除 (\d+) 条$/, (m) => `Deleted ${m[1]} item(s)`],
  [/^没有找到「(.*)」相关的视频。$/, (m) => `No videos found for "${m[1]}".`],
  [/^请求失败 \((\d+)\)$/, (m) => `Request failed (${m[1]})`],
  [/^为「(.*)」设置新密码（至少 6 位）$/, (m) => `Set a new password for "${m[1]}" (at least 6 characters)`],
  [/^删除媒体库「(.*)」？索引中该库的视频及收藏\/足迹会一并清理（磁盘文件不会动）。$/, (m) => `Delete library "${m[1]}"? Indexed videos, favorites and history of this library will be removed (files on disk are untouched).`],
  [/^删除用户「(.*)」？其收藏和足迹也会一并删除。$/, (m) => `Delete user "${m[1]}"? Their favorites and history will be removed as well.`],
  [/^错误 (\d+)$/, (m) => `errors ${m[1]}`],
];

const available = ["zh", "en"];

function resolveLang() {
  let pref = "system";
  try { pref = (globalThis.STPrefs && STPrefs.get().lang) || "system"; } catch (e) { /* ignore */ }
  if (pref === "zh" || pref === "en") return pref;
  const nav = (navigator.language || "zh-CN").toLowerCase();
  return nav.indexOf("zh") === 0 ? "zh" : "en";
}

let cachedLang = resolveLang();

export function langs() {
  return available.slice();
}

export function t(zh, vars) {
  let out = zh;
  if (currentLang() !== "zh") {
    out = lookupEn(zh, null) ?? zh;
  }
  if (vars) {
    for (const k of Object.keys(vars)) {
      out = out.replace(new RegExp("\\{" + k + "\\}", "g"), () => String(vars[k]));
    }
  }
  return out;
}

function currentLang() {
  const r = resolveLang();
  if (r !== cachedLang) { cachedLang = r; }
  return r;
}

const CJK = /[\u3400-\u9fff]/;
const origText = new WeakMap();
const origAttr = new WeakMap();
const SKIP_SEL = ".md-body, .ann-body, .ov-ann, pre, code, .res-title, .card-title, .dbg";

function translateStr(text) {
  if (!CJK.test(text)) return text;
  return lookupEn(text, null) ?? text;
}

function skipNode(node) {
  const el = node.nodeType === 3 ? node.parentElement : node;
  if (!el || !el.closest) return false;
  return !!el.closest(SKIP_SEL);
}

function translateTextNode(node) {
  if (skipNode(node)) return;
  const raw = node.nodeValue;
  if (!raw) return;
  if (currentLang() === "en") {
    if (!CJK.test(raw)) return;
    if (!origText.has(node)) origText.set(node, raw);
    const m = raw.match(/^(\s*)([\s\S]*?)(\s*)$/);
    const core = m[2].replace(/\s+/g, " ");
    const tr = translateStr(core);
    if (tr !== core) {
      const target = m[1] + tr + m[3];
      if (target !== raw) node.nodeValue = target;
    }
  } else if (origText.has(node)) {
    const orig = origText.get(node);
    if (raw !== orig) node.nodeValue = orig;
  }
}

function translateAttrs(el) {
  if (!el || el.nodeType !== 1) return;
  for (const attr of ["placeholder", "aria-label", "title"]) {
    const val = el.getAttribute(attr);
    if (val == null) continue;
    let store = origAttr.get(el);
    if (!store) { store = {}; origAttr.set(el, store); }
    if (currentLang() === "en") {
      if (!CJK.test(val)) continue;
      if (!(attr in store)) store[attr] = val;
      const tr = translateStr(val.trim());
      if (tr !== val.trim()) el.setAttribute(attr, tr);
    } else if (attr in store) {
      if (val !== store[attr]) el.setAttribute(attr, store[attr]);
    }
  }
}

function walkAll(root, fn) {
  if (!root) return;
  if (root.nodeType === 3) { fn(root); return; }
  if (root.nodeType === 1) fn(root);
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT, {
    acceptNode(n) {
      return skipNode(n) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT;
    },
  });
  let n;
  while ((n = walker.nextNode())) fn(n);
}

function translateAny(node) {
  if (node.nodeType === 3) translateTextNode(node);
  else if (node.nodeType === 1) translateAttrs(node);
}

let observer = null;
function ensureObserver() {
  if (observer || !document.body) return;
  observer = new MutationObserver((muts) => {
    for (const m of muts) {
      if (m.type === "childList") {
        m.addedNodes.forEach((n) => { if (n.isConnected) walkAll(n, translateAny); });
      } else if (m.type === "characterData") {
        if (m.target.isConnected && m.target.parentElement) translateTextNode(m.target);
      } else if (m.type === "attributes") {
        translateAttrs(m.target);
      }
    }
  });
  observer.observe(document.body, {
    childList: true,
    subtree: true,
    characterData: true,
    attributes: true,
    attributeFilter: ["placeholder", "aria-label", "title"],
  });
}

export function applyLanguage() {
  const lang = resolveLang();
  cachedLang = lang;
  document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
  if (!document.body) return;
  ensureObserver();
  walkAll(document.body, translateAny);
  // The DOM walker can only restore text nodes it has seen in their original language. Text
  // rendered by JavaScript while another language was active (server log lines, status rows)
  // has no Chinese original to restore, so views that own such data re-render themselves on
  // this event instead of relying on the walker.
  window.dispatchEvent(new CustomEvent("st:lang", { detail: { lang } }));
}

window.STI18N = { t, tpl, applyLanguage, resolveLang, currentLang, langs: () => available.slice() };

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", () => { ensureObserver(); applyLanguage(); });
} else {
  ensureObserver();
  applyLanguage();
}
