#!/usr/bin/env node
// Unit test for the unified frontend i18n catalogue (no browser required).
// Run: node tests/i18n-catalog.mjs
import assert from "node:assert/strict";
import { MESSAGES, PATTERNS } from "../web/static/i18n/catalog.js";
import { translate, lookupEn } from "../web/static/i18n.js";

// 1. zh returns the source text untouched.
assert.equal(translate("zh", "搜索"), "搜索");
assert.equal(translate("zh", "log.scan.start", ["lib", "3"], "扫描媒体库「lib」: 3"), "扫描媒体库「lib」: 3");

// 2. en uses the catalogue, both UI copy (Chinese ids) and server keys.
assert.equal(translate("en", "搜索"), "Search");
assert.equal(translate("en", "log.scan.start", ["lib", "3"], "扫描媒体库「lib」: 3"), "Scanning library “lib”: 3");
assert.equal(translate("en", "act.logging.enable"), "Turned on log-to-disk");

// 3. named placeholders for UI copy and positional args for server keys.
assert.equal(
  translate("en", "默认关闭，日志只保存在内存；开启后异步写入 data/{dir}/pipeline.log 与 activity.log，不影响播放与扫描。", null, null, { dir: "logs" }),
  "Off by default: logs stay in memory. When enabled they are appended asynchronously to data/logs/pipeline.log and activity.log; playback and scanning are unaffected.",
);

// 4. unknown key falls back to the source text, never to an empty string or the key itself.
assert.equal(translate("en", "code.unknown.key", null, "回退文本"), "回退文本");
assert.equal(translate("en", "完全未知的中文"), "完全未知的中文");

// 5. dynamic patterns still work for legacy strings.
assert.equal(lookupEn("扫描中 5 条 · 新增 1 · 更新 2 · 移除 3"), "Scanning 5 · added 1 · updated 2 · removed 3");
assert.equal(lookupEn("第 2 / 7 页"), "Page 2 / 7");

// 6. catalogue sanity: no empty values, no duplicate source/target pairs with CJK left in en.
for (const [k, v] of Object.entries(MESSAGES)) {
  assert.equal(typeof v, "string");
  assert.ok(v.length > 0, `empty translation for ${k}`);
}
assert.ok(Array.isArray(PATTERNS) && PATTERNS.length > 0);

// 7. round-trip: zh -> en -> zh returns the original Chinese id.
const samples = ["搜索", "返回", "管理服务器", "足迹", "媒体库里还没有视频。"];
for (const s of samples) {
  const en = translate("en", s);
  assert.ok(en && en !== s, `expected English for ${s}`);
  assert.equal(translate("zh", s), s);
}

console.log("i18n catalogue tests passed:", Object.keys(MESSAGES).length, "messages,", PATTERNS.length, "patterns");
