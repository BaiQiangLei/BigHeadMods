import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import logoUrl from "./assets/logo.png";
import "./styles.css";

const win = getCurrentWindow();

interface ModDef {
  id: string;
  name?: string;
  desc?: string;
  project_url?: string;
  version?: string;
  default_checked?: boolean;
  requires?: string[];
  repo?: string;
  release_api?: string;
  url?: string;
  path?: string;
}

interface SettingsDto {
  target: string;
  proxy: string;
  manifest_src: string;
  overrides: Record<string, string>;
}

interface TargetCandidateDto {
  path: string;
  exe_name: string;
  has_vise: boolean;
  source: string;
}

let targetCandidates: TargetCandidateDto[] = [];
let targetMenuOpen = false;
let targetScanning = false;

function setTargetMenuOpen(open: boolean) {
  targetMenuOpen = open;
  document.getElementById("target-menu")?.classList.toggle("hidden", !open);
  if (open) renderTargetMenu();
}

function renderTargetMenu() {
  const menu = document.getElementById("target-menu");
  if (!menu) return;
  const cur = (document.getElementById("input-target") as HTMLInputElement | null)?.value.trim().toLowerCase() || "";
  if (targetScanning) {
    menu.innerHTML = `<div class="combo-empty">正在扫描电脑上的运行器目录（Vodka / Larp 启动器）…</div>`;
    return;
  }
  if (targetCandidates.length === 0) {
    menu.innerHTML = `<div class="combo-empty">暂未自动扫描到运行器目录，可点「浏览…」选择，或手动输入路径后按回车保存。</div>`;
    return;
  }
  const items = targetCandidates
    .map((c) => {
      const active = c.path.toLowerCase() === cur ? " active" : "";
      const badge = c.has_vise ? `<span class="ci-vise-badge">已装 VISE</span>` : "";
      const srcLabel = c.source === "启动器配置" ? "启动器默认启动路径（推荐）" : c.source;
      return `<div class="combo-item${active}" data-path="${escapeHtml(c.path)}" title="${escapeHtml(c.path)}">
        <div class="ci-path">${escapeHtml(c.path)}</div>
        <div class="ci-meta">${badge}<span>运行器：${escapeHtml(c.exe_name)} · 来源：${escapeHtml(srcLabel)}</span></div>
      </div>`;
    })
    .join("");
  menu.innerHTML = `<div class="combo-hint">扫描到 ${targetCandidates.length} 个运行器目录，点击切换；也可手动输入路径后回车</div>${items}`;
}

function warnIfDifferentFromLauncher(targetPath: string, showStatus: boolean) {
  const t = targetPath.trim().replace(/[\\/]+$/, "").toLowerCase();
  const cfg = targetCandidates.find((c) => c.source === "启动器配置");
  if (!cfg || !t) return;
  if (t !== cfg.path.trim().replace(/[\\/]+$/, "").toLowerCase()) {
    const msg = `当前目录与启动器默认启动的运行器目录不一致（当前：${targetPath}，启动器默认：${cfg.path}），装到这里对默认启动的那份不生效`;
    appendLog(`[提醒] ${msg}`);
    if (showStatus) setStatus(`注意：当前目录不是启动器默认启动目录（启动器默认：${cfg.path}）`);
  }
}

async function applyTargetPath(path: string, statusMsg: string) {
  (document.getElementById("input-target") as HTMLInputElement).value = path;
  await saveSettings();
  setStatus(statusMsg);
  renderTargetMenu();
  warnIfDifferentFromLauncher(path, true);
  await scanLocal();
  refreshUtilityIfVisible();
}

async function discoverTargets(auto = false, openAfter = false) {
  if (targetScanning) return;
  targetScanning = true;
  const btn = document.getElementById("btn-rescan-target") as HTMLButtonElement | null;
  if (btn) {
    btn.disabled = true;
    btn.textContent = "扫描中…";
  }
  if (targetMenuOpen) renderTargetMenu();
  try {
    const cur = (document.getElementById("input-target") as HTMLInputElement).value.trim();
    targetCandidates = await invoke<TargetCandidateDto[]>("discover_targets", { currentTarget: cur });
    appendLog(`安装目录自动扫描完成：发现 ${targetCandidates.length} 个运行器目录`);
    if (auto && !cur && targetCandidates.length > 0) {
      const best = targetCandidates[0];
      await applyTargetPath(best.path, `已自动定位安装目录：${best.path}（点右侧 ▾ 可切换其它目录）`);
    } else {
      warnIfDifferentFromLauncher(cur, auto);
    }
    if (openAfter) setTargetMenuOpen(true);
    else renderTargetMenu();
  } catch (e) {
    appendLog(`安装目录扫描失败: ${e}`);
    if (openAfter) setTargetMenuOpen(true);
  } finally {
    targetScanning = false;
    if (btn) {
      btn.disabled = false;
      btn.textContent = "扫描";
    }
    if (targetMenuOpen) renderTargetMenu();
  }
}

let modDefs: ModDef[] = [];
const CHECKED_STORAGE_KEY = "bhm.checked.v1";
function loadSavedChecked(): Record<string, boolean> {
  try {
    return JSON.parse(localStorage.getItem(CHECKED_STORAGE_KEY) || "{}") || {};
  } catch {
    return {};
  }
}
function saveCheckedMap() {
  try {
    localStorage.setItem(CHECKED_STORAGE_KEY, JSON.stringify(checkedMap));
  } catch {
    // ignore storage errors
  }
}
let checkedMap: Record<string, boolean> = loadSavedChecked();
let localVersions: Record<string, string> = {};
let onlineVersions: Record<string, string> = {};
let sourcesMap: Record<string, string> = {};
let overrides: Record<string, string> = {};
let currentFilter = "全部";
let overrideTargetId = "";
let forceReinstall = false;
let busy = false;

function setStatus(msg: string) {
  document.getElementById("status-text")!.textContent = msg;
}

function normVer(s: string): string {
  let t = (s || "").trim().replace(/^[vV]/, "");
  if (t.endsWith("-compat")) t = t.slice(0, -7);
  return t;
}

function computeStatus(m: ModDef): { text: string; cls: string; src: string; loc: string; onl: string } {
  const id = m.id;
  const loc = localVersions[id] ?? "未安装";
  const hasOnline = Boolean(m.repo || m.release_api);
  const onl = onlineVersions[id] ?? (hasOnline ? "查询中…" : m.version ?? "—");
  const src = overrides[id]
    ? "本地指定"
    : sourcesMap[id] ?? (m.url || m.repo || m.release_api ? "在线下载" : "本地包就绪");

  let text = "已安装";
  let cls = "st-ok";
  if (loc === "未安装") {
    text = "未安装";
    cls = "st-dim";
  } else if (onl === "查询中…") {
    text = "查询中";
    cls = "st-dim";
  } else if (onl === "获取失败") {
    text = "已安装";
    cls = "st-dim";
  } else if (loc.endsWith("条") || loc === "未知版本") {
    text = "已安装";
    cls = "st-ok";
  } else if (normVer(loc) === normVer(onl)) {
    text = "已是最新";
    cls = "st-ok";
  } else {
    text = "可更新";
    cls = "st-upd";
  }
  return { text, cls, src, loc, onl };
}

function rowDisplay(m: ModDef) {
  const st = computeStatus(m);
  return { ...m, ...st, checked: Boolean(checkedMap[m.id]) };
}

function visibleRows() {
  return modDefs.map(rowDisplay).filter((r) => {
    if (currentFilter === "已勾选") return r.checked;
    if (currentFilter === "可更新") return r.text === "可更新";
    return true;
  });
}

function escapeHtml(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

function checkedIds(): string[] {
  return modDefs.filter((m) => checkedMap[m.id]).map((m) => m.id);
}

function updateInstallBtn() {
  const btn = document.getElementById("btn-install-main") as HTMLButtonElement | null;
  if (!btn) return;
  btn.disabled = busy;
  btn.textContent = busy ? "安装中…" : `▶ 安装/更新勾选 (${checkedIds().length})`;
}

function renderHead() {
  const cols = ["勾选", "Mod 名称", "介绍", "本地版本", "上线版本", "来源", "状态", "查看项目"];
  document.getElementById("list-head")!.innerHTML = cols.map((c, i) => `<div class="${i === 2 ? "head-desc" : ""}">${c}</div>`).join("");
}

function renderRows() {
  saveCheckedMap();
  updateInstallBtn();
  const body = document.getElementById("list-body")!;
  const scrollTop = body.scrollTop;
  const list = visibleRows();
  if (list.length === 0) {
    body.innerHTML = `<div class="empty-tip">${modDefs.length === 0 ? "正在加载清单…" : "当前筛选下没有 Mod"}</div>`;
    return;
  }
  body.innerHTML = list
    .map((r) => {
      const cls = ["mod-row", r.checked ? "selected" : ""].filter(Boolean).join(" ");
      const name = escapeHtml(r.name || r.id) + (overrides[r.id] ? " ✓" : "");
      const desc = (r.desc || "").trim() || "—";
      return `<div class="${cls}" data-id="${r.id}">
        <div><span class="checkbox ${r.checked ? "checked" : ""}" data-check="${r.id}"></span></div>
        <div class="cell-name" title="${escapeHtml(name)}">${name}</div>
        <div class="cell-desc" title="${escapeHtml(desc)}">${escapeHtml(desc)}</div>
        <div title="${escapeHtml(r.loc)}">${escapeHtml(r.loc)}</div>
        <div title="${escapeHtml(r.onl)}">${escapeHtml(r.onl)}</div>
        <div>${escapeHtml(r.src)}</div>
        <div class="cell-status ${r.cls}">${r.text}</div>
        <div class="cell-action"><button type="button" class="row-view-btn" data-view="${escapeHtml(r.id)}" title="在浏览器打开该 Mod 对应的项目地址">查看项目</button></div>
      </div>`;
    })
    .join("");
  body.scrollTop = scrollTop;
}

const logLines: string[] = [];
const LOG_MAX_LINES = 3000;

function getLogFilter() {
  const el = document.getElementById("input-log-filter") as HTMLInputElement | null;
  return el ? el.value.trim().toLowerCase() : "";
}

function renderLogView() {
  const box = document.getElementById("log-body");
  if (!box) return;
  const f = getLogFilter();
  const shown = f ? logLines.filter((l) => l.toLowerCase().includes(f)) : logLines;
  box.innerHTML = "";
  for (const item of shown) {
    const div = document.createElement("div");
    div.className = "log-line";
    div.textContent = item;
    box.appendChild(div);
  }
  const countEl = document.getElementById("log-count");
  if (countEl) countEl.textContent = f ? `${shown.length} / ${logLines.length} 条` : `${logLines.length} 条`;
  if ((document.getElementById("chk-log-autoscroll") as HTMLInputElement | null)?.checked !== false) {
    box.scrollTop = box.scrollHeight;
  }
}

function appendLog(msg: string) {
  const time = new Date().toLocaleTimeString("zh-CN", { hour12: false });
  const text = `[${time}] ${msg}`;
  logLines.push(text);
  while (logLines.length > LOG_MAX_LINES) logLines.shift();

  const box = document.getElementById("log-body");
  if (!box) return;
  const f = getLogFilter();
  if (!f || text.toLowerCase().includes(f)) {
    const line = document.createElement("div");
    line.className = "log-line";
    line.textContent = text;
    box.appendChild(line);
    while (box.children.length > LOG_MAX_LINES) box.removeChild(box.firstChild!);
  }
  const countEl = document.getElementById("log-count");
  if (countEl) {
    countEl.textContent = f ? `${box.children.length} / ${logLines.length} 条` : `${logLines.length} 条`;
  }
  if ((document.getElementById("chk-log-autoscroll") as HTMLInputElement | null)?.checked !== false) {
    box.scrollTop = box.scrollHeight;
  }
}

function inputVals() {
  const target = (document.getElementById("input-target") as HTMLInputElement).value.trim();
  const proxy = (document.getElementById("input-proxy") as HTMLInputElement).value.trim();
  const manifestSrc = (document.getElementById("input-manifest") as HTMLInputElement).value.trim();
  return { target, proxy, manifestSrc };
}

async function saveSettings() {
  const v = inputVals();
  try {
    await invoke("save_settings", { target: v.target, proxy: v.proxy, manifestSrc: v.manifestSrc });
  } catch (e) {
    appendLog(`保存设置失败: ${e}`);
  }
}

async function scanLocal() {
  const target = inputVals().target;
  if (!target) return;
  try {
    const res = await invoke<{ local: Record<string, string>; sources: Record<string, string> }>("scan_local", { target });
    localVersions = res.local;
    sourcesMap = res.sources;
    renderRows();
  } catch (e) {
    appendLog(`本地版本扫描失败: ${e}`);
  }
}

async function refreshOnline(force: boolean) {
  const proxy = inputVals().proxy;
  setStatus(force ? "正在强制查询官方最新版本…" : "正在查询官方最新版本…");
  try {
    await invoke("query_online", { proxy, force });
  } catch (e) {
    appendLog(`版本查询启动失败: ${e}`);
  }
}

async function loadAll() {
  await saveSettings();
  const { proxy, manifestSrc } = inputVals();
  setStatus("正在读取清单…");
  appendLog(`读取清单: ${manifestSrc || "默认清单"}`);
  try {
    const res = await invoke<{ mods: ModDef[] }>("load_manifest", { src: manifestSrc, proxy });
    modDefs = res.mods || [];
    for (const m of modDefs) {
      if (!(m.id in checkedMap)) {
        checkedMap[m.id] = m.default_checked !== undefined ? Boolean(m.default_checked) : false;
      }
      if (m.repo || m.release_api) {
        if (!(m.id in onlineVersions) || onlineVersions[m.id] === "获取失败") {
          onlineVersions[m.id] = "查询中…";
        }
      } else {
        onlineVersions[m.id] = m.version ?? "—";
      }
    }
    renderRows();
    setStatus(`清单已加载，共 ${modDefs.length} 项`);
    void checkAppUpdate(true);
    await scanLocal();
    await refreshOnline(false);
  } catch (e) {
    setStatus(`清单加载失败: ${e}`);
    appendLog(`清单加载失败: ${e}`);
  }
}

async function startInstall() {
  if (busy) {
    setStatus("已有安装任务正在执行，请稍候…");
    return;
  }
  const { target, proxy } = inputVals();
  const ids = checkedIds();
  if (ids.length === 0) {
    setStatus("没有勾选任何 Mod，请先点击列表勾选要安装的项");
    return;
  }
  if (!target) {
    setStatus("请先在上方「安装目录」选择启动器所在文件夹");
    document.getElementById("input-target")?.focus();
    return;
  }

  await saveSettings();
  appendLog(`========== 开始安装 ${ids.length} 项 ==========`);
  setStatus("正在安装/更新，请查看日志…");
  setBusy(true);
  try {
    await invoke("start_install", { ids, target, proxy, force: forceReinstall });
  } catch (e) {
    appendLog(`无法启动安装: ${e}`);
    setStatus(`安装启动失败: ${e}`);
    setBusy(false);
  }
}

function setBusy(b: boolean) {
  busy = b;
  updateInstallBtn();
}

let appUpdate: { current: string; latest: string; available: boolean; notes: string } | null = null;

function renderAppUpdateBtn(info: { current: string; latest: string; available: boolean; notes: string }) {
  appUpdate = info;
  const btn = document.getElementById("btn-app-update") as HTMLButtonElement | null;
  if (!btn) return;
  if (info.available) {
    btn.className = "btn btn-pink btn-sm";
    btn.textContent = `升级到 v${info.latest}`;
  } else {
    btn.className = "btn btn-dark btn-sm";
    btn.textContent = "检查更新";
  }
}

async function checkAppUpdate(silent: boolean) {
  try {
    const info = await invoke<{ current: string; latest: string; available: boolean; notes: string }>("check_app_update");
    renderAppUpdateBtn(info);
    if (info.available) {
      if (!silent) setStatus(`发现新版本 v${info.latest}，点击左下角「升级到 v${info.latest}」即可自动更新重启`);
      else setStatus(`发现新版本 v${info.latest}，左下角可直接升级`);
      appendLog(`[更新] 检测到新版本 v${info.latest}（当前 v${info.current}）${info.notes ? "：" + info.notes : ""}`);
    } else if (!silent) {
      setStatus(`当前已是最新版本 v${info.current}`);
    }
  } catch (e) {
    if (!silent) setStatus(`检查更新失败：${e}（确认清单里已配置 app_update）`);
  }
}

async function copyTextToClipboard(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    try {
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      const ok = document.execCommand("copy");
      document.body.removeChild(ta);
      return ok;
    } catch {
      return false;
    }
  }
}

function bindLogPageActions() {
  document.getElementById("status-text")!.addEventListener("click", () => {
    switchToTab("logs");
  });

  document.getElementById("input-log-filter")!.addEventListener("input", () => {
    renderLogView();
  });

  document.getElementById("chk-log-autoscroll")!.addEventListener("change", (e) => {
    if ((e.target as HTMLInputElement).checked) {
      const box = document.getElementById("log-body")!;
      box.scrollTop = box.scrollHeight;
    }
  });

  document.getElementById("btn-log-copy-all")!.addEventListener("click", async () => {
    const f = getLogFilter();
    const lines = f ? logLines.filter((l) => l.toLowerCase().includes(f)) : logLines;
    if (lines.length === 0) { setStatus("暂无日志可复制"); return; }
    const ok = await copyTextToClipboard(lines.join("\n"));
    setStatus(ok
      ? `已复制${f ? "筛选后的" : "全部"}运行日志（${lines.length} 条）到剪贴板`
      : "复制失败，请用鼠标选中日志后按 Ctrl+C");
  });

  document.getElementById("btn-log-copy-sel")!.addEventListener("click", async () => {
    const sel = window.getSelection();
    const selText = sel ? sel.toString() : "";
    if (!selText.trim()) {
      setStatus("请先在日志区域用鼠标选中一段文字，再点「复制选中」（也可直接按 Ctrl+C）");
      return;
    }
    const ok = await copyTextToClipboard(selText);
    setStatus(ok ? "已复制选中的日志内容" : "复制失败，请直接按 Ctrl+C");
  });

  document.getElementById("btn-log-export")!.addEventListener("click", async () => {
    if (logLines.length === 0) { setStatus("暂无日志可导出"); return; }
    try {
      const saved = await invoke<string>("save_log_file", { content: logLines.join("\n") + "\n" });
      if (saved) setStatus(`日志已导出到：${saved}`);
    } catch (e) {
      setStatus(`导出日志失败: ${e}`);
    }
  });

  document.getElementById("btn-log-clear")!.addEventListener("click", () => {
    logLines.length = 0;
    renderLogView();
    setStatus("运行日志已清空");
  });
}

function setupWindowControls() {
  document.getElementById("btn-min")!.addEventListener("click", () => win.minimize());
  document.getElementById("btn-max")!.addEventListener("click", () => win.toggleMaximize());
  document.getElementById("btn-close")!.addEventListener("click", () => win.close());

  const topbar = document.getElementById("topbar")!;
  topbar.addEventListener("mousedown", (e) => {
    const target = e.target as HTMLElement;
    if (e.button !== 0) return;
    if (target.closest("button") || target.closest(".nav-pill")) return;
    e.preventDefault();
    win.startDragging();
  });
  topbar.addEventListener("dblclick", (e) => {
    const target = e.target as HTMLElement;
    if (target.closest("button") || target.closest(".nav-pill")) return;
    win.toggleMaximize();
  });

  document.getElementById("resize-grip")!.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    win.startResizeDragging("SouthEast");
  });

  document.addEventListener("contextmenu", (e) => e.preventDefault());
}

const TAB_IDS = ["mods", "tools", "logs", "help"];

function switchToTab(t: string) {
  for (const o of TAB_IDS) {
    document.getElementById(`tab-${o}`)!.classList.toggle("active", o === t);
    document.getElementById(`view-${o}`)!.classList.toggle("hidden", o !== t);
  }
  if (t === "tools") refreshUtilityStatus();
  if (t === "logs") renderLogView();
}

function setupTabs() {
  for (const t of TAB_IDS) {
    document.getElementById(`tab-${t}`)!.addEventListener("click", () => switchToTab(t));
  }
}

interface UtilityStatus {
  larpExe: string;
  f10ZhActive: boolean;
  origDir: string;
  origCommit?: string | null;
  zhCommit?: string | null;
  zhVersionMatch?: boolean;
  modmeeLockLeaveFront?: string | null;
  modmeeLanguage?: string | null;
  intimacyState: string;
  speedUp?: string | null;
  speedDown?: string | null;
  npcOutfits?: string | null;
  faceTattoos?: string | null;
}

function setBadge(id: string, text: string, cls: string) {
  const el = document.getElementById(id)!;
  el.textContent = text;
  el.className = `badge ${cls}`;
}

interface TequilaStatusDto {
  found: boolean;
  dir: string;
  larpExe: string;
  activeCore: "zh" | "original" | "other" | "none";
  zhPresent: boolean;
  zhVersion?: string;
  hidePipelineBanner?: boolean;
}

function baseName(p: string) {
  return p ? (p.split(/[\\/]/).pop() || p) : "";
}

async function refreshTequilaStatus() {
  const badge = document.getElementById("st-tq-mode");
  if (!badge) return;
  try {
    const st = await invoke<TequilaStatusDto>("tequila_get_status", { target: inputVals().target });
    if (!st.found) {
      setBadge("st-tq-mode", "未检测到 Tequila", "b-dim");
      document.getElementById("tq-core-info")!.textContent = "未找到 Tequila 核心，请在「模组管理」切换安装目录或配置好 Tequila 启动器。";
      return;
    }
    const coreDesc = st.activeCore === "zh"
      ? (st.zhVersion === "最新" ? "中文核心 · 词典最新" : `中文核心 · 词典${st.zhVersion || "待更新"}`)
      : st.activeCore === "original"
        ? "英文原版核心"
        : "未配置";
    document.getElementById("tq-core-info")!.textContent =
      `Tequila 目录：${st.dir}\n当前启动核心：${baseName(st.larpExe) || "未配置"}（${coreDesc}）`;
    if (st.activeCore === "zh") {
      const isLatest = st.zhVersion === "最新";
      setBadge("st-tq-mode", isLatest ? "中文 F10 已开启（最新）" : "中文已开启（词典非最新，点更新）", isLatest ? "b-green" : "b-pink");
    } else {
      setBadge("st-tq-mode", "当前为英文原版", "b-dim");
    }
  } catch (e) {
    appendLog(`读取 Tequila 状态失败: ${e}`);
  }
}

interface RuntimeItemDto {
  id: string;
  name: string;
  folder: string;
  optional: boolean;
  status: "verified" | "missing" | "mismatch";
  missing: string[];
  mismatched: string[];
}

interface RuntimeStatusDto {
  found: boolean;
  dir: string;
  kind: "tequila" | "vodka" | "";
  label: string;
  runtimes: RuntimeItemDto[];
}

function setRtListExpanded(expanded: boolean) {
  const listEl = document.getElementById("rt-list")!;
  const hintEl = document.getElementById("rt-toggle-hint")!;
  listEl.classList.toggle("hidden", !expanded);
  hintEl.textContent = expanded ? "收起明细 ▴" : "展开明细 ▾";
}

async function refreshRuntimeStatus() {
  const badge = document.getElementById("st-rt-mode");
  if (!badge) return;
  try {
    const cur = inputVals().target;
    const st = await invoke<RuntimeStatusDto>("runtime_get_status", { target: cur, fallbackTarget: "" });
    const infoEl = document.getElementById("rt-target-info")!;
    const sumEl = document.getElementById("rt-summary")!;
    const listEl = document.getElementById("rt-list")!;
    if (!st.found) {
      setBadge("st-rt-mode", "安装目录不匹配", "b-dim");
      infoEl.textContent = cur
        ? `当前「模组管理」安装目录：${cur}（目录内未找到 tequila.exe / vodka-continued.exe / vodka.exe，请到上方切换安装目录）`
        : "尚未选择安装目录，请先到「模组管理」选择启动器所在目录。";
      sumEl.textContent = "未识别到运行库目标目录";
      listEl.innerHTML = "";
      return;
    }
    const kindText = st.kind === "tequila" ? "Tequila 校验标准（MFG 1.8.2）" : "Vodka 校验标准（MFG 1.8.1）";
    infoEl.textContent = `当前安装目录：${st.dir}（识别为 ${st.label}，按 ${kindText} 校验）`;

    const rt = st.runtimes || [];
    const okCount = rt.filter((r) => r.status === "verified").length;
    const needCount = rt.filter((r) => r.status !== "verified" && !r.optional).length;
    setBadge("st-rt-mode", `${st.label} · 已通过 ${okCount}/${rt.length}`, okCount === rt.length ? "b-green" : needCount === 0 ? "b-pink" : "b-dim");
    sumEl.textContent = `已验证 ${okCount} / ${rt.length} 项通过官方哈希校验`;
    listEl.innerHTML = rt
      .map((r) => {
        let stBadge: string;
        if (r.status === "verified") {
          stBadge = `<span class="badge b-green">已通过</span>`;
        } else if (r.status === "missing") {
          stBadge = `<span class="badge b-dim">${r.optional ? "可选 · " : ""}缺失</span>`;
        } else {
          stBadge = `<span class="badge b-pink">哈希不符</span>`;
        }
        const btnLabel = r.status === "verified" ? "重装" : r.status === "missing" ? "安装" : "修复";
        const btnCls = r.status === "verified" ? "btn-dark" : "btn-pink";
        return `<div class="tq-rt-row" title="${escapeHtml(r.name)}（目录：${escapeHtml(r.folder || ".\\")}）">
          <span class="tq-rt-name">${escapeHtml(r.name)}${r.optional && !r.name.includes("可选") ? "（可选）" : ""}</span>
          <span class="tq-rt-right">${stBadge}<button type="button" class="btn ${btnCls} btn-sm rt-item-btn" data-rt-id="${escapeHtml(r.id)}">${btnLabel}</button></span>
        </div>`;
      })
      .join("");
  } catch (e) {
    appendLog(`读取运行库状态失败: ${e}`);
  }
}

function refreshUtilityIfVisible() {
  if (!document.getElementById("view-tools")?.classList.contains("hidden")) {
    void refreshUtilityStatus();
  }
}

async function refreshUtilityStatus() {
  void refreshTequilaStatus();
  void refreshRuntimeStatus();
  const target = inputVals().target;
  try {
    const st = await invoke<UtilityStatus>("utility_status", { target });
    const f10Badge = st.f10ZhActive
      ? st.zhVersionMatch === false
        ? "中文核心版本滞后，点更新"
        : "中文 F10 已开启（版本一致）"
      : "当前为英文原版";
    setBadge("st-f10-mode", f10Badge, st.f10ZhActive ? (st.zhVersionMatch === false ? "b-pink" : "b-green") : "b-dim");
    const larpName = baseName(st.larpExe);
    const coreTag = st.f10ZhActive ? (st.zhVersionMatch === false ? "（中文核心 · 版本滞后）" : "（中文核心）") : larpName ? "（英文原版）" : "";
    document.getElementById("tools-larp-path")!.textContent =
      `核心目录：${st.origDir || inputVals().target || "未设置"}\n当前启动核心：${larpName || "未配置"}${coreTag}`;

    const lock = st.modmeeLockLeaveFront ?? "未设置";
    setBadge("st-modmee-lock", lock === "1" ? "共存已开启 (=1)" : `当前 lock_leave_front=${lock}`, lock === "1" ? "b-green" : "b-pink");

    if (st.intimacyState === "enabled") {
      setBadge("st-intimacy", "亲密框架：已开启", "b-green");
    } else if (st.intimacyState === "disabled") {
      setBadge("st-intimacy", "亲密框架：已关闭", "b-dim");
    } else {
      setBadge("st-intimacy", "未检测到 visf.dll", "b-dim");
    }
    const spd = st.speedUp ? `当前加速键: ${st.speedUp} / ${st.speedDown || "-"}` : "未找到 intimacy-keys.ini";
    document.getElementById("st-int-keys")!.textContent = `${spd} · F7 菜单 · Backspace 返回/结束`;

    const esOk = st.npcOutfits === "0" && st.faceTattoos === "0";
    setBadge("st-es", esOk ? "防崩溃已优化" : "未优化/未安装", esOk ? "b-green" : "b-dim");
    document.getElementById("st-es-vals")!.textContent = `当前 npc_outfits=${st.npcOutfits ?? "-"}，face_tattoos=${st.faceTattoos ?? "-"}`;
  } catch (e) {
    appendLog(`读取实用功能状态失败: ${e}`);
  }
}

let utilBusy = false;
async function runUtilCmd(cmd: string, args: Record<string, unknown>, btnId?: string) {
  if (utilBusy) return;
  utilBusy = true;
  if (btnId) (document.getElementById(btnId) as HTMLButtonElement).disabled = true;
  try {
    if (cmd === "f10_zh_enable") {
          setStatus("正在开启中文 F10：优先在线下载匹配版本的成品中文核心（免编译），无预编译包时再尝试本机编译…");
    }
    const msg = await invoke<string>(cmd, args);
    setStatus(msg);
    appendLog(`[实用功能] ${msg}`);
  } catch (e) {
    setStatus(`操作失败: ${e}`);
    appendLog(`[实用功能失败] ${e}`);
  } finally {
    utilBusy = false;
    if (btnId) (document.getElementById(btnId) as HTMLButtonElement).disabled = false;
    await refreshUtilityStatus();
  }
}

function bindUtilityActions() {
  const withTarget = () => inputVals().target;
  document.getElementById("btn-f10-on")!.addEventListener("click", () => runUtilCmd("f10_zh_enable", { target: withTarget() }, "btn-f10-on"));
  document.getElementById("btn-f10-off")!.addEventListener("click", () => runUtilCmd("f10_zh_disable", { target: withTarget() }, "btn-f10-off"));

  document.getElementById("btn-tq-zh-on")!.addEventListener("click", () => {
      void runUtilCmd("tequila_zh_install", { target: inputVals().target, proxy: inputVals().proxy }, "btn-tq-zh-on");
  });
  document.getElementById("btn-tq-zh-off")!.addEventListener("click", () => {
    void runUtilCmd("tequila_zh_restore", { target: inputVals().target }, "btn-tq-zh-off");
  });
  document.getElementById("btn-rt-toggle")!.addEventListener("click", () => {
    const listEl = document.getElementById("rt-list")!;
    setRtListExpanded(listEl.classList.contains("hidden"));
  });
  document.getElementById("btn-rt-open-cache")!.addEventListener("click", async () => {
    const dir = inputVals().target;
    if (!dir) { setStatus("请先在「模组管理」选择安装目录"); return; }
    const cacheDir = dir.replace(/[\\/]+$/, "") + "\\.mod-pack-cache";
    try {
      await invoke("open_folder", { path: cacheDir });
    } catch (e) { setStatus(String(e)); }
  });
  document.getElementById("btn-rt-install")!.addEventListener("click", () => {
      const includeOptional = (document.getElementById("chk-rt-optional") as HTMLInputElement).checked;
    void runUtilCmd("runtime_install", {
      target: inputVals().target,
      fallbackTarget: "",
      ids: [],
      includeOptional,
      allDetected: false,
      proxy: inputVals().proxy,
    }, "btn-rt-install");
  });
  document.getElementById("rt-list")!.addEventListener("click", (e) => {
    const btn = (e.target as HTMLElement).closest<HTMLButtonElement>(".rt-item-btn");
    if (!btn || utilBusy) return;
    const id = btn.dataset.rtId || "";
    if (!id) return;
      void runUtilCmd("runtime_install", {
      target: inputVals().target,
      fallbackTarget: "",
      ids: [id],
      includeOptional: true,
      allDetected: false,
      proxy: inputVals().proxy,
    });
  });
  document.getElementById("btn-modmee-lock")!.addEventListener("click", () => runUtilCmd("modmee_fix_coexist", { target: withTarget() }, "btn-modmee-lock"));
  document.getElementById("btn-int-on")!.addEventListener("click", () => runUtilCmd("intimacy_set_enabled", { target: withTarget(), enable: true }, "btn-int-on"));
  document.getElementById("btn-int-off")!.addEventListener("click", () => runUtilCmd("intimacy_set_enabled", { target: withTarget(), enable: false }, "btn-int-off"));
  document.getElementById("btn-int-ws")!.addEventListener("click", () => runUtilCmd("intimacy_ws_speed", { target: withTarget() }, "btn-int-ws"));
  document.getElementById("btn-es-fix")!.addEventListener("click", () => runUtilCmd("extendedshops_fix", { target: withTarget() }, "btn-es-fix"));

  document.getElementById("btn-open-root")!.addEventListener("click", async () => {
    const t = withTarget();
    try { await invoke("open_folder", { path: t }); } catch (e) { setStatus(String(e)); }
  });
  document.getElementById("btn-open-plugins")!.addEventListener("click", async () => {
    const p = withTarget().replace(/[\/]+$/, "") + "\plugins";
    try { await invoke("open_folder", { path: p }); } catch (e) { setStatus(String(e)); }
  });
  document.getElementById("btn-open-mods")!.addEventListener("click", async () => {
    const p = withTarget().replace(/[\/]+$/, "") + "\mods";
    try { await invoke("open_folder", { path: p }); } catch (e) { setStatus(String(e)); }
  });
}

function setupUiEvents() {
  renderHead();
  renderRows();

  const body = document.getElementById("list-body")!;
  body.addEventListener("click", async (e) => {
    const target = e.target as HTMLElement;
    const viewBtn = target.closest<HTMLElement>(".row-view-btn");
    if (viewBtn) {
      e.stopPropagation();
      const m = modDefs.find((x) => x.id === viewBtn.dataset.view);
      const url = m?.project_url || (m?.repo ? `https://github.com/${m.repo}` : "") || (m?.path && /^https?:\/\//.test(m.path) ? m.path : "");
      if (!url) {
        setStatus("该 Mod 暂无项目地址");
        return;
      }
      try {
        await invoke("open_url", { url });
      } catch (err) {
        setStatus(`打开项目地址失败: ${err}`);
      }
      return;
    }
    const rowEl = target.closest<HTMLElement>(".mod-row");
    if (!rowEl) return;
    const id = rowEl.dataset.id!;
    checkedMap[id] = !checkedMap[id];
    renderRows();
  });

  document.querySelectorAll<HTMLElement>(".filter-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".filter-btn").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      currentFilter = btn.dataset.filter!;
      renderRows();
      setStatus(`筛选：${currentFilter}（${visibleRows().length} 项）`);
    });
  });

  document.getElementById("btn-check-all")!.addEventListener("click", () => {
    modDefs.forEach((m) => (checkedMap[m.id] = true));
    renderRows();
  });
  document.getElementById("btn-uncheck-all")!.addEventListener("click", () => {
    modDefs.forEach((m) => (checkedMap[m.id] = false));
    renderRows();
  });
  document.getElementById("switch-force")!.addEventListener("click", () => {
    forceReinstall = !forceReinstall;
    document.getElementById("switch-force")!.classList.toggle("on", forceReinstall);
  });

  document.getElementById("btn-browse")!.addEventListener("click", async () => {
    try {
      setTargetMenuOpen(false);
      const dir = await invoke<string | null>("pick_folder");
      if (dir) {
        await applyTargetPath(dir, `已选择安装目录: ${dir}`);
      }
    } catch (e) {
      appendLog(`目录选择失败: ${e}`);
    }
  });

  document.getElementById("btn-target-dropdown")!.addEventListener("click", (e) => {
    e.stopPropagation();
    const next = !targetMenuOpen;
    setTargetMenuOpen(next);
    if (next && targetCandidates.length === 0 && !targetScanning) {
      void discoverTargets(false, false);
    }
  });

  document.getElementById("btn-rescan-target")!.addEventListener("click", () => {
    void discoverTargets(false, true);
  });

  document.getElementById("target-menu")!.addEventListener("click", async (e) => {
    const item = (e.target as HTMLElement).closest<HTMLElement>(".combo-item");
    if (!item || !item.dataset.path) return;
    e.stopPropagation();
    const chosen = item.dataset.path;
    setTargetMenuOpen(false);
    await applyTargetPath(chosen, `已选择安装目录: ${chosen}`);
  });

  const targetInput = document.getElementById("input-target") as HTMLInputElement;
  targetInput.addEventListener("keydown", async (e) => {
    if (e.key === "Escape") {
      setTargetMenuOpen(false);
    } else if (e.key === "ArrowDown" && !targetMenuOpen) {
      setTargetMenuOpen(true);
    } else if (e.key === "Enter") {
      setTargetMenuOpen(false);
      await saveSettings();
      await scanLocal();
      setStatus(`已保存安装目录: ${targetInput.value.trim()}`);
    }
  });

  document.addEventListener("click", (e) => {
    if (!(e.target as HTMLElement).closest("#target-combo")) setTargetMenuOpen(false);
  });

  document.getElementById("btn-refresh-list")!.addEventListener("click", () => loadAll());
  document.getElementById("btn-refresh-ver")!.addEventListener("click", () => refreshOnline(true));

  for (const id of ["input-target", "input-proxy", "input-manifest"]) {
    document.getElementById(id)!.addEventListener("change", async () => {
      await saveSettings();
      if (id !== "input-manifest") await scanLocal();
      if (id === "input-target") refreshUtilityIfVisible();
    });
  }

  document.getElementById("input-manifest")!.addEventListener("keydown", (e) => {
    if ((e as KeyboardEvent).key === "Enter") loadAll();
  });

  // Local package override modal
  const modal = document.getElementById("local-modal")!;
  document.getElementById("btn-local-pkg")!.addEventListener("click", () => {
    const ids = checkedIds();
    if (ids.length === 0) {
      setStatus("请先勾选 1 个要指定本地包的 Mod");
      return;
    }
    if (ids.length > 1) {
      setStatus(`当前勾选了 ${ids.length} 个 Mod，指定本地包请只勾选 1 个`);
      return;
    }
    overrideTargetId = ids[0];
    const m = modDefs.find((x) => x.id === overrideTargetId);
    document.getElementById("local-modal-target")!.textContent = `为勾选的「${m?.name || overrideTargetId}」选择本地压缩包或文件夹`;
    modal.classList.remove("hidden");
  });
  document.getElementById("modal-cancel")!.addEventListener("click", () => modal.classList.add("hidden"));

  async function applyLocalOverride(kind: "zip" | "dir") {
    modal.classList.add("hidden");
    const id = overrideTargetId;
    if (!id) return;
    try {
      const path = kind === "zip" ? await invoke<string | null>("pick_zip_file") : await invoke<string | null>("pick_folder");
      if (!path) return;
      overrides = await invoke<Record<string, string>>("set_override", { id, path });
      appendLog(`已为 ${id} 指定本地包: ${path}`);
      setStatus(`已为勾选的「${id}」指定本地包`);
      renderRows();
      await scanLocal();
    } catch (e) {
      appendLog(`指定本地包失败: ${e}`);
    }
  }
  document.getElementById("modal-pick-zip")!.addEventListener("click", () => applyLocalOverride("zip"));
  document.getElementById("modal-pick-dir")!.addEventListener("click", () => applyLocalOverride("dir"));

  document.getElementById("btn-clear-override")!.addEventListener("click", async () => {
    const ids = checkedIds();
    if (ids.length === 0) {
      setStatus("请先勾选要清除本地覆盖的 Mod");
      return;
    }
    try {
      overrides = await invoke<Record<string, string>>("clear_overrides", { ids });
      setStatus(`已清除 ${ids.length} 个勾选 Mod 的本地包覆盖`);
      renderRows();
      await scanLocal();
    } catch (e) {
      appendLog(`清除覆盖失败: ${e}`);
    }
  });

  document.getElementById("btn-install-main")!.addEventListener("click", () => startInstall());

  const uninstallModal = document.getElementById("uninstall-modal")!;
  document.getElementById("btn-uninstall")!.addEventListener("click", () => {
    if (busy) {
      setStatus("当前有任务正在执行，请稍候再卸载");
      return;
    }
    const ids = checkedIds();
    if (ids.length === 0) {
      setStatus("请先勾选要卸载的 Mod，再点「卸载勾选…」");
      return;
    }
    const names = ids.map((id) => modDefs.find((m) => m.id === id)?.name || id);
    const preview = names.slice(0, 8).join("、") + (names.length > 8 ? ` 等 ${names.length} 项` : `（共 ${names.length} 项）`);
    document.getElementById("uninstall-modal-text")!.textContent = `即将卸载 ${preview}。`;
    uninstallModal.classList.remove("hidden");
  });
  document.getElementById("btn-uninstall-cancel")!.addEventListener("click", () => uninstallModal.classList.add("hidden"));
  document.getElementById("btn-uninstall-confirm")!.addEventListener("click", async () => {
    uninstallModal.classList.add("hidden");
    if (busy) return;
    const ids = checkedIds();
    if (ids.length === 0) {
      setStatus("没有勾选要卸载的 Mod");
      return;
    }
    const { target, proxy } = inputVals();
    if (!target) {
      setStatus("请先选择上方「安装目录」");
      return;
    }
    await saveSettings();
      appendLog(`========== 开始卸载 ${ids.length} 项（${ids.join(", ")}） ==========`);
    setStatus("正在卸载，请查看日志…");
    setBusy(true);
    try {
      await invoke("uninstall_mods", { ids, target, proxy });
    } catch (e) {
      appendLog(`卸载启动失败: ${e}`);
      setStatus(`卸载失败: ${e}`);
      setBusy(false);
    }
  });

  document.getElementById("btn-app-update")!.addEventListener("click", async () => {
    const cur = appUpdate;
    if (!cur?.available) {
      await checkAppUpdate(false);
      return;
    }
    const btn = document.getElementById("btn-app-update") as HTMLButtonElement;
    btn.disabled = true;
    btn.textContent = "正在下载更新…";
      setStatus("正在下载并校验新版本，完成后会自动重启…");
    try {
      await invoke("apply_app_update");
    } catch (e) {
      appendLog(`[更新失败] ${e}`);
      setStatus(`更新失败: ${e}`);
      btn.disabled = false;
      renderAppUpdateBtn(cur);
    }
  });


  document.getElementById("btn-qq-group")!.addEventListener("click", async () => {
    const qq = "1132587908";
    let ok = false;
    try {
      await navigator.clipboard.writeText(qq);
      ok = true;
    } catch {
      try {
        const ta = document.createElement("textarea");
        ta.value = qq;
        document.body.appendChild(ta);
        ta.select();
        ok = document.execCommand("copy");
        document.body.removeChild(ta);
      } catch {}
    }
    setStatus(ok ? `QQ 群号 ${qq} 已复制，可直接去 QQ 搜索加入` : `QQ 群号：${qq}`);
    appendLog(`QQ 群号：${qq}${ok ? "（已复制）" : ""}`);
  });

}

async function setupBackendListeners() {
  await listen<{ id: string; version: string; error?: string | null }>("bhm-online", (ev) => {
    const p = ev.payload;
    onlineVersions[p.id] = p.version;
    if (p.error) appendLog(`上线版本查询失败 (${p.id}): ${p.error}`);
    renderRows();
  });

  await listen<{ ok?: number; total?: number; error?: string }>("bhm-online-done", (ev) => {
    const p = ev.payload;
    if (p.error) {
      setStatus(`上线版本查询失败: ${p.error}`);
      appendLog(`上线版本查询失败: ${p.error}`);
    } else {
      setStatus(`上线版本查询完成（${p.ok ?? 0}/${p.total ?? 0} 个在线源已更新）`);
    }
  });

  await listen<{ kind: string; message: string }>("bhm-event", (ev) => {
    if (ev.payload.kind === "log") {
      appendLog(ev.payload.message);
      setStatus(ev.payload.message);
    }
  });

  await listen<{ message: string; error?: string | null }>("bhm-done", async (ev) => {
    setBusy(false);
    setStatus(ev.payload.message);
    appendLog(`========== ${ev.payload.message} ==========`);
    await scanLocal();
    await refreshOnline(false);
  });
}

async function init() {
  const logoImg = document.getElementById("brand-logo") as HTMLImageElement;
  logoImg.src = logoUrl;
  logoImg.style.display = "block";

  setupWindowControls();
  setupTabs();
  setupUiEvents();
  bindUtilityActions();
  bindLogPageActions();
  await setupBackendListeners();

  try {
    const ver = await invoke<string>("app_version");
    document.getElementById("ver-badge")!.textContent = `v${ver}`;
  } catch {
    // fallback text remains
  }

  try {
    const s = await invoke<SettingsDto>("get_settings");
    (document.getElementById("input-target") as HTMLInputElement).value = s.target || "";
    (document.getElementById("input-proxy") as HTMLInputElement).value = s.proxy || "";
    (document.getElementById("input-manifest") as HTMLInputElement).value = s.manifest_src || "";
    overrides = s.overrides || {};
  } catch (e) {
    appendLog(`读取配置失败: ${e}`);
  }

  await loadAll();
  void discoverTargets(true);
}

init();
