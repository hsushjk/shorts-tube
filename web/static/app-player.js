/* Player compatibility entry: re-exports every module under ./player/ so existing imports
   from "./app-player.js" (and the app.js namespace) keep working unchanged. */
export * from "./player/cards.js";
export * from "./player/feed.js";
export * from "./player/playback.js";
export * from "./player/progress.js";
export * from "./player/layout.js";
export * from "./player/tracks.js";
export * from "./player/debug.js";

import { hooks } from "./app-core.js";
import { ensurePlaying, loadFeed, pauseAll, resumeActive } from "./player/feed.js";
import { applyImmersive, applyLoop, syncCapsules } from "./player/playback.js";
import { syncDebug } from "./player/debug.js";

Object.assign(hooks, { applyImmersive, applyLoop, ensurePlaying, loadFeed, pauseAll, resumeActive, syncCapsules, syncDebug });
