# MagpieRS 上游基线（UPSTREAM_BASELINE）

> 采集时间：2026-12-26（Phase 0）
> 工作区：`/Users/kuse/Projects/magpie-rs`，分支 `feat/rust-rewrite`
> 上游参考：`https://github.com/yetone/magpie.git`
> Fork：`https://github.com/kusesad-1122/magpie.git`

## 1. 基线锚点

| 项目 | 值 |
|---|---|
| `BASE_UPSTREAM_SHA` | `6617cf56ad1f792d8387c8c60411f2072c29e3ae` |
| 上游 tag | `v0.1.7663`（`main` 最新，2026-12-26 00:20:36 +0800） |
| 本机现役 App | `/Applications/magpie.app`，`CFBundleShortVersionString = 0.1.5447`，Bundle ID `com.yetone.magpie`，主二进制 `109,008,880` bytes |
| 现役版本对应上游 tag | `v0.1.5447` → commit `ad9589dddc6f0552a32b025ff9465cdde1bd29cb`（2026-12-02T23:06:14Z） |
| 两版本间隔 | GitHub compare `v0.1.5447...v0.1.7663`：`ahead_by = 4036` commits |
| Go 规模 | `internal/` 143 个顶层子包；168 个含 `.go` 的包目录；3256 个非测试 + 7932 个测试 = 11188 个 `.go` 文件（含嵌套） |
| 前端资源 | `internal/gui/assets/` 533 个文件：CSS 12、JS 267、SVG 216、PNG 30、其他 8 |
| 本地配置目录 | `~/.config/magpie/` 111 个顶层条目（只读核对，未修改、未输出任何字段值） |

## 2. 配置 Schema 差异（v0.1.5447 → BASE）

`internal/settings/settings.go` 中 `Settings` struct 的 JSON tags：

| 指标 | v0.1.5447 | BASE (v0.1.7663) | 差异 |
|---|---:|---:|---:|
| `Settings` JSON tags | 267 | 346 | **+79 新增 / 0 删除** |

本机现役 `~/.config/magpie/settings.json` 顶层 46 个 key，全部包含在 v0.1.5447 的 267 个字段中，也全部包含在 BASE 的 346 个字段中（100% 向前兼容）。

### BASE 新增的 79 个字段（按字母序）

`agentRedact`, `cardColumns`, `cardHide`, `checkinAllOff`, `checkinAllOffBy`, `checkinAtOf`, `claudeCodeNoDownload`, `claudeReads`, `claudeWarmAtOf`, `clientLooks`, `codexDaybreak`, `codexImages`, `conciseOutput`, `defaultWindow`, `fallback`, `fallbackFont`, `gatewayKeysUsageHidden`, `groupDraft`, `groupDraftEffort`, `imageReaderSystem`, `keepHeldAfter`, `localKey`, `maskingOff`, `mcpTelemetry`, `modelEffortDeciders`, `modelNotes`, `navFolded`, `noGroupSavings`, `noGroupTokens`, `noNameLinks`, `noSavings`, `noSavingsCard`, `noSavingsPanel`, `noWhatsNew`, `openInTray`, `orcaCodexAsTUI`, `ownModelsShown`, `pageReader`, `panelArtHidden`, `passCodes`, `pickerTiersHidden`, `pluginPagesFolded`, `pluginSpendsWallet`, `providerFirst`, `providerGroups`, `providerUngroupedAt`, `providerUngroupedFolded`, `quotaEvery`, `redactImagesOff`, `redactImagesStrict`, `redactModelDevice`, `redactNewGroups`, `relayCheckins`, `retryCodes`, `retryCount`, `searchFetch`, `showRequestText`, `skillCheckOff`, `skydive`, `skydivePrefs`, `speechToText`, `syncProxy`, `syncProxyCustom`, `textToSpeech`, `translate`, `translateOK`, `translateSkills`, `trayNoActivity`, `tunnels`, `useFor`, `useForChosen`, `useForHintOff`, `useForLeft`, `useForShown`, `wallpaperDir`, `wallpaperFile`, `wallpaperOff`, `wallpaperOrder`, `whatsNew`

### 其他配置文件结构（仅字段名，不含任何值）

| 文件 | 顶层结构 | 字段 |
|---|---|---|
| `providers.json` | object | `groups`, `pluginLeft`, `providers`, `searches`, `searchesSet` |
| `plugins.json` | object | `plugins` |
| `library.json` | object | `applied`, `icons`, `instructions`, `mcp`, `plugins`, `pluginsOffered`, `skills` |
| `gateway.json` | object | `addr`, `host`, `pid`, `serves`, `started`, `version` |
| `caller-keys.json` | array | 每项 `id`, `lan`, `name`, `secret`（敏感，绝不入仓） |

> 真实凭据、cookie、`logins.json`、`caller-keys.json`、`*.token`、`gemini-signatures/` 与备份均由根 `.gitignore` 托管块与 CI 秘密扫描拦截；本文档不记录任何字段值。

## 3. 插件宿主协议差异（v0.1.5447 → BASE）

脚本位于 `internal/plugin/`：

| 文件 | v0.1.5447 行数 | BASE 行数 | 行数变化 | 字节变化 | diff 变更行 |
|---|---:|---:|---:|---:|---:|
| `host.js` | 4278 | 5512 | +1234 | 191147 → 251775 | 1560 |
| `opens.js` | 196 | 349 | +153 | 7739 → 13810 | 153 |
| `pi.js` | 1110 | 1114 | +4 | 45603 → 45817 | 12 |
| 合计 | 5584 | 6975 | +1391 | — | — |

### 协议消息面

- 请求/响应帧格式未变：`{id, method, params}` ↔ `{id, result}` / `{id, error}`。
- 控制方法未变：`abort`、`credit`（`{method: "credit", params: {id, n}}` 归还背压窗口）。
- 流式 fetch 事件未变：`head` → `chunk`（base64）→ `result: null`。
- 宿主 → magpie 事件：v0.1.5447 共 12 种（`auth`, `chunk`, `head`, `heavy`, `load`, `log`, `recovered`, `renewing`, `signIn`, `tag`, `toast`, `usage`）；BASE 共 14 种，新增 `cliProgress`（下载进度 `{provider, done, total}`）与 `loading`（`{spec}`）。
- `host.js` 顶层函数：170 → 211（新增 41 个、删除 0 个）。新增函数包括 `lazyRequest`, `asksSkills`, `searchHook`, `cliProgressTo`, `tellRenewing`, `underRenewLock`, `withFiles`, `withTyped`, `reportUnhandled`, `cancelAuthorization`, `signInCtx`, `renewedWhose` 等，覆盖懒加载、技能搜索 hook、CLI 进度、续期锁与多账号续期。
- `host.js` 协议头注释（1–35 行）两版本完全一致；多账号槽位 `provider` / `provider#slot` 与 `AsyncLocalStorage` 语义保持一致。

### 对 MagpieRS 的约束

- `magpie-plugin-bun` 必须原样内嵌 BASE 的 `host.js` / `opens.js` / `pi.js`（当前以 `include_str!` 编译期嵌入，单测校验 `credit` / `abort` / `head` / `chunk` 字面量）。
- `magpie-plugin-protocol` 的类型需同时兼容两版本事件；未知事件按透传处理。
- Phase 2 的 22 插件回归必须覆盖 `cliProgress`、`loading` 新事件以及续期锁路径。

## 4. 其他基线事实

- 本机现役 `v0.1.5447` 与 BASE 相差 4036 个 commits；本机 `settings.json` 的 46 个字段在两版本中均存在。
- 全仓秘密扫描（16756 个受控文件）命中 144 处，全部位于上游 Go 测试夹具与 `site/` 文档的占位 token 测试串；本项目 CI 门禁扫描范围为 `rust/**`、`.github/workflows/rust-macos-x86_64.yml` 与 `.gitignore`（0 命中），根目录 Go 原码按红线保持只读。
- 本机 `v0.1.5447` 与 BASE 的差异基线由 Phase 0 冻结；后续 Phase 的 1:1 验收以 `BASE_UPSTREAM_SHA` 为准，同时兼容 `v0.1.5447` 既有配置。
