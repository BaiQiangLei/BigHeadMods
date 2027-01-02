import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import logoUrl from "./assets/logo.png";
import { setupResourcesPage } from "./resources";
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
  type?: string;
  source_name?: string;
  category?: string;
  framework?: string;
  mode_install?: Record<string, Partial<ModDef>>;
  cover?: string;
  installer_note?: string;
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
let busyKind: "install" | "uninstall" | null = null;
let activeTaskIds: string[] = [];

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

function rowDisplay(rawM: ModDef) {
  const m = effectiveForMode(rawM);
  const st = computeStatus(m);
  return { ...m, ...st, id: rawM.id, name: rawM.name, cover: rawM.cover, project_url: rawM.project_url, checked: Boolean(checkedMap[rawM.id]) };
}

let searchQuery = "";
let activeSource = "";
let activeCategory = "";
let activeFramework: "vise" | "vicehook" = (() => {
  try { return localStorage.getItem("bhm.frameworkMode") === "vicehook" ? "vicehook" : "vise"; } catch { return "vise"; }
})();
let onlyStandalone = false;
let sortBy = "default";

const FAV_STORAGE_KEY = "bhm.favorites.v1";
let favMap: Record<string, boolean> = (() => {
  try {
    const v = JSON.parse(localStorage.getItem(FAV_STORAGE_KEY) || "{}");
    return v && typeof v === "object" && !Array.isArray(v) ? v : {};
  } catch {
    return {};
  }
})();

function saveFavMap() {
  try { localStorage.setItem(FAV_STORAGE_KEY, JSON.stringify(favMap)); } catch {}
}

function toggleFavorite(id: string) {
  if (!id) return;
  if (favMap[id]) delete favMap[id];
  else favMap[id] = true;
  saveFavMap();
  renderRows();
}

const HEAT_STORAGE_KEY = "bhm.heat.v1";
let heatMap: Record<string, number> = (() => {
  try {
    const v = JSON.parse(localStorage.getItem(HEAT_STORAGE_KEY) || "{}");
    return v && typeof v === "object" && !Array.isArray(v) ? v : {};
  } catch {
    return {};
  }
})();

function heatOf(id: string): number {
  return heatMap[id] || 0;
}

async function refreshModHeat() {
  try {
    const res = await invoke<Record<string, number>>("fetch_mod_heat", { proxy: inputVals().proxy });
    if (res && typeof res === "object") {
      heatMap = res;
      try { localStorage.setItem(HEAT_STORAGE_KEY, JSON.stringify(heatMap)); } catch {}
      renderRows();
    }
  } catch {
    // 网络不可达时保留上次缓存的热度值，不打断主流程
  }
}
let modViewMode: "grid" | "list" = (() => {
  try { return localStorage.getItem("bhm.modViewMode") === "list" ? "list" : "grid"; } catch { return "grid"; }
})();
let detailModId = "";
let editingSourceId = "";
let pendingUninstallIds: string[] = [];

const MOD_CATEGORY_MAP: Record<string, string> = {
  vise: "运行与前置",
  modmee: "角色外观",
  "modmee-zh-cn": "角色外观",
  "visf-port": "互动框架",
  allgarages99: "房产与车库",
  homestead: "房产与车库",
  vicegarage: "房产与车库",
  extendedshops: "商业与扩展",
  x3gps: "地图与手机",
  "phone-kit": "地图与手机",
  supergta: "超能力与战斗",
  ironman: "超能力与战斗",
  "gore-unified-vi": "超能力与战斗",
  "vi-emotes": "动作与表情",
  "real-car-logos": "载具与操控",
  truekeys: "载具与操控",
};

function categoryOf(m: ModDef) {
  return (m.category && m.category.trim()) || MOD_CATEGORY_MAP[m.id] || "其它模组";
}

function effectiveForMode(m: ModDef): ModDef {
  if (activeFramework === "vicehook" && m.mode_install && m.mode_install.vicehook) {
    return { ...m, ...m.mode_install.vicehook };
  }
  return m;
}

function loaderReqOf(rawM: ModDef): "vise" | "vicehook" | "none" {
  const first = effectiveForMode(rawM);
  if (first.id === "vise") return "vise";
  if (first.id === "vicehook") return "vicehook";
  const visited = new Set<string>([first.id]);
  let needVise = false;
  let needVh = false;
  const walk = (m: ModDef) => {
    const eff = effectiveForMode(m);
    for (const r of eff.requires || []) {
      const rid = String(r).toLowerCase();
      if (rid === "vise") needVise = true;
      else if (rid === "vicehook") needVh = true;
      if (!visited.has(rid)) {
        visited.add(rid);
        const target = modDefs.find((d) => d.id === rid);
        if (target) {
          if (target.id === "vise") needVise = true;
          if (target.id === "vicehook") needVh = true;
          walk(target);
        }
      }
    }
  };
  walk(first);
  if (needVise && needVh) return activeFramework === "vicehook" ? "vicehook" : "vise";
  if (needVise) return "vise";
  if (needVh) return "vicehook";
  return "none";
}

function prereqBadgeInfo(m: ModDef): { label: string; cls: string; tip: string } {
  const g = loaderReqOf(m);
  if (g === "vicehook") {
    return { label: m.id === "vicehook" ? "ViceHook" : "需 ViceHook", cls: "pq-vh", tip: "当前前置模式：ViceHook（装到 mods/，需开启启动器 Native mods）" };
  }
  if (g === "vise") {
    return { label: m.id === "vise" ? "VISE" : "需 VISE", cls: "pq-vise", tip: "当前前置模式：VISE" };
  }
  return { label: "独立模组", cls: "pq-none", tip: "独立模组：不需要 VISE 或 ViceHook 前置框架" };
}

function renderFrameworkButtons() {
  document.querySelectorAll<HTMLButtonElement>(".fw-mode-btn").forEach((b) => {
    const sel = b.dataset.fw === activeFramework;
    b.classList.toggle("active", sel && !onlyStandalone);
    b.classList.toggle("fw-retained", sel && onlyStandalone);
  });
  document.getElementById("btn-fw-standalone")?.classList.toggle("active", onlyStandalone);
}

function modThemeIdx(id: string) {
  let h = 0;
  for (let i = 0; i < id.length; i++) h = (h * 31 + id.charCodeAt(i)) >>> 0;
  return h % 6;
}

const MOD_BADGE_MAP: Record<string, string> = {
  vise: "VISE",
  modmee: "MODMEE",
  "modmee-zh-cn": "汉化",
  "visf-port": "VISF",
  allgarages99: "车库",
  extendedshops: "商店",
  homestead: "房产",
  x3gps: "GPS",
  "phone-kit": "手机",
  supergta: "超能力",
  vicegarage: "停车",
  "vi-emotes": "舞蹈",
  "real-car-logos": "车标",
  ironman: "钢铁侠",
  truekeys: "键鼠",
  "gore-unified-vi": "断肢",
};

function modWatermark(m: ModDef) {
  if (MOD_BADGE_MAP[m.id]) return MOD_BADGE_MAP[m.id];
  const firstAscii = (m.name || "").match(/[A-Za-z][A-Za-z0-9]{1,6}/);
  if (firstAscii) return firstAscii[0].toUpperCase();
  return m.id.replace(/[^a-zA-Z0-9]/g, "").toUpperCase().slice(0, 6) || "MOD";
}

function modSourceLabel(m: ModDef) {
  return (m.source_name && m.source_name.trim()) || "BigHead官方源";
}

function escapeHtml(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

function checkedIds(): string[] {
  return modDefs.filter((m) => checkedMap[m.id]).map((m) => m.id);
}

function updatableIds(): string[] {
  return modDefs.filter((m) => rowDisplay(m).text === "可更新").map((m) => m.id);
}

function updateInstallBtn() {
  const btn = document.getElementById("btn-install-main") as HTMLButtonElement | null;
  if (!btn) return;
  const n = updatableIds().length;
  btn.disabled = busy || n === 0;
  if (busy) {
    btn.innerHTML = `<span class="btn-spinner"></span><span>${busyKind === "uninstall" ? "卸载中…" : "安装更新中…"}</span>`;
  } else {
    btn.textContent = n > 0 ? `一键更新 (${n})` : "全部已是最新";
  }
  btn.title = busy ? "有任务正在执行，请稍候" : "只更新有新版本的已安装模组，已是最新的会自动跳过";
}

function actionBtnHtml(r: ReturnType<typeof rowDisplay>, mode: "card" | "row"): string {
  const isCard = mode === "card";
  const baseCls = isCard ? "btn card-install-btn" : "row-op-btn";
  const attr = (act: string) => isCard
    ? `data-card-action="${act}" data-id="${escapeHtml(r.id)}"`
    : `data-row-action="${act}" data-row-id="${escapeHtml(r.id)}"`;
  const wrapStart = isCard ? `<div class="card-btn-group">` : `<div class="row-ops">`;
  const wrapEnd = `</div>`;

  if (busy) {
    const targeted = activeTaskIds.includes(r.id);
    if (targeted) {
      const txt = busyKind === "uninstall" ? "卸载中…" : r.loc === "未安装" ? "安装中…" : "更新中…";
      const btnCls = isCard ? `${baseCls} is-loading` : `${baseCls} is-loading`;
      return `<button type="button" class="${btnCls}" disabled title="正在处理中，请稍候…"><span class="btn-spinner"></span><span>${txt}</span></button>`;
    }
    const lockTitle = utilBusy ? "实用功能正在执行中，模组操作已暂时锁定" : "有模组正在安装或卸载，其余按钮已暂时锁定";
    const lockAttr = `disabled title="${lockTitle}"`;
    const lockCls = isCard ? `${baseCls} btn-locked` : `${baseCls} btn-locked`;
    const inner = r.loc === "未安装"
      ? `<button type="button" class="${lockCls}" ${attr("install")} ${lockAttr}>安装</button>`
      : `${r.text === "可更新" ? `<button type="button" class="${lockCls}" ${attr("update")} ${lockAttr}>更新</button>` : ""}<button type="button" class="${lockCls} ${isCard ? "btn-uninstall-sm" : "row-op-un"}" ${attr("uninstall")} ${lockAttr}>卸载</button>`;
    return isCard && inner.startsWith("<div") === false && (r.loc === "未安装") ? inner : `${wrapStart}${inner}${wrapEnd}`;
  }

  if (utilBusy) {
    const lockAttr = `disabled title="实用功能正在执行中，模组操作已暂时锁定"`;
    return r.loc === "未安装"
      ? `<button type="button" class="${baseCls} btn-locked" ${attr("install")} ${lockAttr}>安装</button>`
      : `${wrapStart}${r.text === "可更新" ? `<button type="button" class="${baseCls} btn-locked" ${attr("update")} ${lockAttr}>更新</button>` : ""}<button type="button" class="${baseCls} ${isCard ? "btn-uninstall-sm" : "row-op-un"} btn-locked" ${attr("uninstall")} ${lockAttr}>卸载</button>${wrapEnd}`;
  }

  if (r.loc === "未安装") {
    return `<button type="button" class="${isCard ? "btn btn-pink card-install-btn" : "row-op-btn"}" ${attr("install")}>安装</button>`;
  }
  const unCls = isCard ? "btn btn-dark card-install-btn btn-uninstall-sm" : "row-op-btn row-op-un";
  const upBtn = r.text === "可更新"
    ? `<button type="button" class="${isCard ? "btn btn-pink card-install-btn" : "row-op-btn"}" ${attr("update")}>更新</button>`
    : "";
  return `${wrapStart}${upBtn}<button type="button" class="${unCls}" ${attr("uninstall")}>卸载</button>${wrapEnd}`;
}

async function updateAllOutdated() {
  const ids = updatableIds();
  await startInstallForIds(ids, "当前没有需要更新的 Mod（已是最新的会自动跳过）");
}

function renderHead() {
  const cols = ["Mod 名称", "介绍", "本地版本", "上线版本", "来源", "状态", "查看项目", "操作"];
  document.getElementById("list-head")!.innerHTML = cols.map((c, i) => `<div class="${i === 1 ? "head-desc" : ""}">${c}</div>`).join("");
}

function visibleRows() {
  const q = searchQuery.trim().toLowerCase();
  const list = modDefs.map(rowDisplay).filter((r) => {
    if (currentFilter === "已勾选" && !r.checked) return false;
    if (currentFilter === "可更新" && r.text !== "可更新") return false;
    if (currentFilter === "已安装" && r.loc === "未安装") return false;
    if (currentFilter === "已收藏" && !favMap[r.id]) return false;
    if (activeSource && modSourceLabel(r) !== activeSource) return false;
    if (activeCategory && categoryOf(r) !== activeCategory) return false;
    const reqFw = loaderReqOf(r);
    if (onlyStandalone) {
      if (reqFw !== "none") return false;
    } else if (activeFramework === "vise") {
      if (reqFw === "vicehook") return false;
    } else if (activeFramework === "vicehook") {
      if (reqFw === "vise") return false;
    }
    if (q) {
      const pqExtra = reqFw === "none" ? "不需要前置 独立模组 免前置 无前置" : `${reqFw} 前置`;
      const hay = `${r.name || ""} ${r.id} ${r.desc || ""} ${categoryOf(r)} ${modSourceLabel(r)} ${prereqBadgeInfo(r).label} ${pqExtra}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });
  if (sortBy === "heat") list.sort((a, b) => heatOf(b.id) - heatOf(a.id));
  else if (sortBy === "name") list.sort((a, b) => (a.name || a.id).localeCompare(b.name || b.id, "zh-CN"));
  else if (sortBy === "installed") list.sort((a, b) => Number(b.loc !== "未安装") - Number(a.loc !== "未安装"));
  else if (sortBy === "update") list.sort((a, b) => Number(b.text === "可更新") - Number(a.text === "可更新"));
  return list;
}

function catChoiceList(): { value: string; label: string }[] {
  const cats: string[] = [];
  for (const m of modDefs) {
    const c = categoryOf(m);
    if (!cats.includes(c)) cats.push(c);
  }
  return [{ value: "", label: "所有分类" }, ...cats.map((c) => ({ value: c, label: c }))];
}

const SORT_CHOICES = [
  { value: "default", label: "默认顺序" },
  { value: "heat", label: "热度最高" },
  { value: "name", label: "名称 A-Z" },
  { value: "installed", label: "已安装优先" },
  { value: "update", label: "可更新优先" },
];

function renderNiceDropMenus() {
  const cats = catChoiceList();
  if (activeCategory && !cats.some((c) => c.value === activeCategory)) activeCategory = "";
  const catMenu = document.getElementById("ndrop-cat-menu")!;
  catMenu.innerHTML = cats.map((c) => `<button type="button" class="ndrop-item ${c.value === activeCategory ? "active" : ""}" data-val="${escapeHtml(c.value)}"><span>${escapeHtml(c.label)}</span>${c.value === activeCategory ? '<span class="ndrop-check">✓</span>' : ""}</button>`).join("");
  document.getElementById("ndrop-cat-label")!.textContent = cats.find((c) => c.value === activeCategory)?.label || "所有分类";

  const sortMenu = document.getElementById("ndrop-sort-menu")!;
  sortMenu.innerHTML = SORT_CHOICES.map((c) => `<button type="button" class="ndrop-item ${c.value === sortBy ? "active" : ""}" data-val="${escapeHtml(c.value)}"><span>${escapeHtml(c.label)}</span>${c.value === sortBy ? '<span class="ndrop-check">✓</span>' : ""}</button>`).join("");
  document.getElementById("ndrop-sort-label")!.textContent = SORT_CHOICES.find((c) => c.value === sortBy)?.label || "默认顺序";
}

function closeAllNiceDrops() {
  for (const id of ["ndrop-cat", "ndrop-sort"]) {
    document.getElementById(id)?.classList.remove("open");
    document.getElementById(`${id}-menu`)?.classList.add("hidden");
  }
}

function syncCategoryOptions() {
  renderNiceDropMenus();
}

function renderSourcePills() {
  const box = document.getElementById("source-pills");
  if (!box) return;
  const names: string[] = [];
  for (const m of modDefs) {
    const n = modSourceLabel(m);
    if (!names.includes(n)) names.push(n);
  }
  if (activeSource && !names.includes(activeSource)) names.push(activeSource);
  box.innerHTML = `<button type="button" class="source-pill ${!activeSource ? "active" : ""}" data-source="">所有来源</button>` +
    names.map((n) => `<button type="button" class="source-pill ${activeSource === n ? "active" : ""}" data-source="${escapeHtml(n)}">${escapeHtml(n)}</button>`).join("");
}

function renderGrid(list: ReturnType<typeof rowDisplay>[]) {
  const grid = document.getElementById("mod-grid")!;
  if (list.length === 0) {
    const emptyMsg = modDefs.length === 0
      ? "正在加载模组清单…"
      : currentFilter === "已收藏"
        ? "还没有收藏的模组，点击卡片左上角的星标或详情页里的「收藏此 Mod」即可加入收藏。"
        : "当前筛选条件下没有匹配的 Mod，试试清空搜索或切换来源/分类。";
    grid.innerHTML = `<div class="empty-grid">${emptyMsg}</div>`;
    return;
  }
  grid.innerHTML = list.map((r) => {
    const m = r as ModDef & typeof r;
    const theme = modThemeIdx(r.id);
    const srcLabel = modSourceLabel(m);
    const cat = categoryOf(m);
    const desc = (r.desc || "").trim() || "暂无介绍";
    const dataUrl = m.cover ? coverDataMap[m.cover] : undefined;
    const coverImg = dataUrl ? `<img class="mod-cover-img" src="${dataUrl}" decoding="async" alt="" />` : "";
    const footBtns = actionBtnHtml(r, "card");
    const instCls = r.loc !== "未安装" ? "is-installed" : "is-uninstalled";
    const isFav = Boolean(favMap[r.id]);
    const favBtnHtml = `<button type="button" class="card-fav-btn${isFav ? " active" : ""}" data-fav-id="${escapeHtml(r.id)}" title="${isFav ? "取消收藏" : "收藏此 Mod"}" aria-label="${isFav ? "取消收藏" : "收藏此 Mod"}"><svg width="15" height="15" viewBox="0 0 24 24" fill="${isFav ? "currentColor" : "none"}" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><path d="M12 2.8l2.85 5.78 6.38.93-4.62 4.5 1.09 6.35L12 17.36l-5.7 3 1.09-6.35-4.62-4.5 6.38-.93z"/></svg></button>`;
    const heat = heatOf(r.id);
    const heatHtml = `<span class="card-heat-badge" title="累计安装 ${heat} 次（全平台用户安装成功次数）"><svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"><path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.072-2.143-.224-4.054 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.153.433-2.294 1-3a2.5 2.5 0 0 0 2.5 2.5z"/></svg><span>${heat}</span></span>`;
    return `<div class="mod-card ${instCls}" data-card-id="${escapeHtml(r.id)}" title="点击查看详情与完整按键说明">
      <div class="mod-cover cover-${theme}">
        ${coverImg}
        <span class="cover-watermark">${escapeHtml(modWatermark(m))}</span>
        ${favBtnHtml}
        <span class="cover-cat">${escapeHtml(cat)}</span>
        ${heatHtml}
        <span class="card-status-pill ${r.cls}">${escapeHtml(r.text)}</span>
      </div>
      <div class="mod-card-body">
        <div class="mod-card-title" title="${escapeHtml(r.name || r.id)}">${escapeHtml(r.name || r.id)}${overrides[r.id] ? " ✓" : ""}</div>
        <div class="mod-card-desc" title="${escapeHtml(desc)}">${escapeHtml(desc)}</div>
        <div class="mod-card-tags"><span class="tag-pill">${escapeHtml(srcLabel)}</span><span class="tag-pill">${escapeHtml(cat)}</span><span class="tag-pill pq-pill ${prereqBadgeInfo(m).cls}" title="${escapeHtml(prereqBadgeInfo(m).tip)}">${escapeHtml(prereqBadgeInfo(m).label)}</span></div>
        <div class="mod-card-foot">
          <div class="card-ver-info">
            <span>本地 ${escapeHtml(r.loc)}</span>
            <span class="card-ver-sub ${r.cls}">${r.text === "未安装" ? escapeHtml(r.onl) : escapeHtml(r.text)}</span>
          </div>
          ${footBtns}
        </div>
      </div>
    </div>`;
  }).join("");
}

function renderRows() {
  saveCheckedMap();
  updateInstallBtn();
  renderNiceDropMenus();
  renderSourcePills();
  renderFrameworkButtons();
  const body = document.getElementById("list-body")!;
  const scrollTop = body.scrollTop;
  const list = visibleRows();
  if (list.length === 0) {
    body.innerHTML = `<div class="empty-tip">${modDefs.length === 0 ? "正在加载清单…" : "当前筛选下没有 Mod"}</div>`;
  } else {
    body.innerHTML = list
      .map((r) => {
        const cls = "mod-row " + (r.loc !== "未安装" ? "is-installed" : "is-uninstalled");
        const name = escapeHtml(r.name || r.id) + (overrides[r.id] ? " ✓" : "");
        const desc = (r.desc || "").trim() || "—";
        const rowOps = actionBtnHtml(r, "row");
        return `<div class="${cls}" data-id="${r.id}">
          <div class="cell-name" title="${escapeHtml(name)}">${name}<span class="row-heat-inline" title="累计安装 ${heatOf(r.id)} 次">热度 ${heatOf(r.id)}</span><span class="prereq-inline ${prereqBadgeInfo(r).cls}" title="${escapeHtml(prereqBadgeInfo(r).tip)}">${escapeHtml(prereqBadgeInfo(r).label)}</span></div>
          <div class="cell-desc" title="${escapeHtml(desc)}">${escapeHtml(desc)}</div>
          <div title="${escapeHtml(r.loc)}">${escapeHtml(r.loc)}</div>
          <div title="${escapeHtml(r.onl)}">${escapeHtml(r.onl)}</div>
          <div>${escapeHtml(r.src)}</div>
          <div class="cell-status ${r.cls}">${r.text}</div>
          <div class="cell-action"><button type="button" class="row-view-btn" data-view="${escapeHtml(r.id)}" title="在浏览器打开该 Mod 对应的项目地址">查看项目</button></div>
          <div class="cell-op">${rowOps}</div>
        </div>`;
      })
      .join("");
    body.scrollTop = scrollTop;
  }
  renderGrid(list);
  const gridEl = document.getElementById("mod-grid")!;
  const listWrap = document.getElementById("list-wrap")!;
  gridEl.classList.toggle("hidden", modViewMode !== "grid");
  listWrap.classList.toggle("hidden", modViewMode !== "list");
  const vmBtn = document.getElementById("btn-view-mode") as HTMLButtonElement | null;
  if (vmBtn) {
    if (modViewMode === "grid") {
      vmBtn.innerHTML = `<svg width="17" height="17" viewBox="0 0 18 18" fill="currentColor"><rect x="1.5" y="1.5" width="6" height="6" rx="1.4"/><rect x="10.5" y="1.5" width="6" height="6" rx="1.4"/><rect x="1.5" y="10.5" width="6" height="6" rx="1.4"/><rect x="10.5" y="10.5" width="6" height="6" rx="1.4"/></svg>`;
      vmBtn.title = "当前：卡片视图（点击切换为列表视图）";
    } else {
      vmBtn.innerHTML = `<svg width="18" height="18" viewBox="0 0 18 18" fill="currentColor"><rect x="1.5" y="2.5" width="2.4" height="2.4" rx="0.6"/><rect x="6" y="2.8" width="10.5" height="1.8" rx="0.9"/><rect x="1.5" y="7.8" width="2.4" height="2.4" rx="0.6"/><rect x="6" y="8.1" width="10.5" height="1.8" rx="0.9"/><rect x="1.5" y="13.1" width="2.4" height="2.4" rx="0.6"/><rect x="6" y="13.4" width="10.5" height="1.8" rx="0.9"/></svg>`;
      vmBtn.title = "当前：列表视图（点击切换为卡片视图）";
    }
  }
  if (detailModId && !document.getElementById("drawer-detail")!.classList.contains("hidden")) {
    fillDetailDrawer(detailModId);
  }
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
  const hasSelection = !!window.getSelection()?.toString();
  if (!hasSelection && (document.getElementById("chk-log-autoscroll") as HTMLInputElement | null)?.checked !== false) {
    box.scrollTop = box.scrollHeight;
  }
}

let lastLogSelection = "";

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
    const res = await invoke<{ local: Record<string, string>; sources: Record<string, string> }>("scan_local", { target, frameworkMode: activeFramework });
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
    syncCategoryOptions();
    renderRows();
    void hydrateCovers();
    void refreshModHeat();
    setStatus(`清单已加载，共 ${modDefs.length} 项`);
    void checkAppUpdate(true);
    await scanLocal();
    await refreshOnline(false);
  } catch (e) {
    setStatus(`清单加载失败: ${e}`);
    appendLog(`清单加载失败: ${e}`);
  }
}

async function startInstallForIds(ids: string[], emptyTip = "没有可安装的 Mod") {
  if (busy) {
    setStatus("已有安装任务正在执行，请稍候…");
    return;
  }
  const { target, proxy } = inputVals();
  if (ids.length === 0) {
    setStatus(emptyTip);
    return;
  }
  if (!target) {
    setStatus("请先在上方「安装目录」选择启动器所在文件夹");
    document.getElementById("input-target")?.focus();
    return;
  }

  await saveSettings();
  busyKind = "install";
  activeTaskIds = [...ids];
  appendLog(`当前前置模式：${activeFramework === "vicehook" ? "ViceHook" : "VISE"}`);
  appendLog(`========== 开始安装 ${ids.length} 项 ==========`);
  const firstName = ids.length === 1 ? (modDefs.find((m) => m.id === ids[0])?.name || ids[0]) : `选中的 ${ids.length} 个模组`;
  setStatus(`正在安装/更新「${firstName}」，期间操作按钮已暂时锁定…`);
  setBusy(true);
  try {
    await invoke("start_install", { ids, target, proxy, force: forceReinstall, frameworkMode: activeFramework });
  } catch (e) {
    appendLog(`无法启动安装: ${e}`);
    setStatus(`安装启动失败: ${e}`);
    setBusy(false);
  }
}

function setBusy(b: boolean) {
  busy = b;
  if (!b) {
    busyKind = null;
    activeTaskIds = [];
  }
  updateInstallBtn();
  renderRows();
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

  const logBox = document.getElementById("log-body")!;
  const selectionInLog = (sel: Selection | null): string => {
    if (!sel || !sel.anchorNode || !logBox.contains(sel.anchorNode)) return "";
    return sel.toString();
  };
  document.addEventListener("selectionchange", () => {
    const t = selectionInLog(window.getSelection());
    if (t.trim()) lastLogSelection = t;
  });
  logBox.addEventListener("mouseup", () => {
    setTimeout(() => {
      const sel = window.getSelection();
      const t = selectionInLog(sel);
      if (t.trim()) lastLogSelection = t;
      else if (sel && (sel.rangeCount === 0 || (sel.anchorNode && logBox.contains(sel.anchorNode)))) lastLogSelection = "";
    }, 0);
  });

  document.getElementById("btn-log-copy-sel")!.addEventListener("click", async () => {
    const live = window.getSelection()?.toString() || "";
    const selText = live.trim() ? live : lastLogSelection;
    if (!selText.trim()) {
      setStatus("请先在日志区域按住鼠标左键框选一段文字，再点「复制选中」（也可直接按 Ctrl+C 或右键复制）");
      return;
    }
    const ok = await copyTextToClipboard(selText);
    setStatus(ok ? `已复制选中的日志（${selText.length} 字）` : "复制失败，请直接按 Ctrl+C");
    if (ok) {
      const btn = document.getElementById("btn-log-copy-sel")!;
      btn.textContent = "已复制 ✓";
      setTimeout(() => { btn.textContent = "复制选中"; }, 1200);
    }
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
    lastLogSelection = "";
    window.getSelection()?.removeAllRanges();
    renderLogView();
    setStatus("运行日志已清空");
  });
}

type MilkTeaInfo = { qr: string | null; source: string; text?: string; url?: string };

type ClearModsResp = {
  dryRun: boolean;
  itemCount: number;
  fileCount: number;
  sizeMb: number;
  sample: string[];
  sampleTruncated: boolean;
  deletedItems: number;
  failed: string[];
  failedTotal: number;
  clearedState: boolean;
  backupCount: number;
  backedUp: number;
  backupFailed: number;
  backupDir: string;
};

function setupClearModsModal() {
  const modal = document.getElementById("clear-mods-modal")!;
  const targetEl = document.getElementById("cm-target")!;
  const savePathsEl = document.getElementById("cm-save-paths")!;
  const summaryEl = document.getElementById("cm-summary")!;
  const listEl = document.getElementById("cm-file-list")!;
  const confirmBtn = document.getElementById("btn-cm-confirm") as HTMLButtonElement;
  const cancelBtn = document.getElementById("btn-cm-cancel") as HTMLButtonElement;
  const backupChk = document.getElementById("chk-cm-backup") as HTMLInputElement;
  const loaderChk = document.getElementById("chk-cm-loaders") as HTMLInputElement;
  const keepDescEl = document.getElementById("cm-keep-desc")!;
  const previewActions = document.getElementById("cm-preview-actions")!;
  const doneActions = document.getElementById("cm-done-actions")!;
  const openBackupBtn = document.getElementById("btn-cm-open-backup") as HTMLButtonElement;
  let previewTarget = "";
  let lastBackupDir = "";
  let lastPlanCount = 0;
  let lastPlanSize = 0;
  let clearing = false;

  const close = () => {
    if (clearing) return;
    modal.classList.add("hidden");
    void scanLocal();
  };

  async function openPreview(target: string) {
    previewTarget = target;
    lastBackupDir = "";
    targetEl.textContent = target;
    const base = target.replace(/[\\/]+$/, "");
    savePathsEl.textContent = `${base}\\plugins\\（Modmee 的 modmee.ini、modmee_*.txt 外观存档等）\n${base}\\mods\\（各模组子目录内的配置/存档）`;
    keepDescEl.textContent = loaderChk.checked
      ? "• 本次连同前置框架一起清除：mods/ 与 scripts/ 全部内容、根目录 ViceHook/VISE 核心（含官方清单内文件）都会删；仍保留启动器、F10 汉化、运行库与下载缓存。"
      : "• 已选择保留前置：保留 ViceHook / VISE 前置核心与自带库、启动器本体、F10 汉化、运行库、下载缓存与游戏本体。";
    summaryEl.textContent = "正在统计待清理内容…";
    listEl.textContent = "";
    previewActions.classList.remove("hidden");
    doneActions.classList.add("hidden");
    confirmBtn.disabled = true;
    confirmBtn.textContent = "确认全部清除";
    modal.classList.remove("hidden");
    try {
      const r = await invoke<ClearModsResp>("clear_all_mods", { target, dryRun: true, includeLoaders: loaderChk.checked });
      if (modal.classList.contains("hidden")) return;
      lastPlanCount = r.itemCount;
      lastPlanSize = r.sizeMb;
      if (r.itemCount === 0) {
        summaryEl.textContent = "未发现需要清理的模组文件（目录已是干净状态，仅剩受保护的前置与运行库）。";
        listEl.textContent = "没有需要删除的第三方模组项。";
      } else {
        summaryEl.textContent = `待清理：${r.itemCount} 个顶层项（含 ${r.fileCount} 个文件），约 ${r.sizeMb} MB；检测到 ${r.backupCount} 个配置/存档文件可备份`;
        listEl.textContent = r.sample.join("\n") + (r.sampleTruncated ? `\n…（仅预览前 100 项，确认后会全部清理）` : "");
        confirmBtn.disabled = false;
      }
    } catch (e) {
      summaryEl.textContent = `无法执行清除：${e}`;
      listEl.textContent = "";
      confirmBtn.disabled = true;
    }
  }

  backupChk.addEventListener("change", () => {
    if (lastPlanCount > 0 && previewActions && !previewActions.classList.contains("hidden")) {
      summaryEl.textContent = `待清理：${lastPlanCount} 个顶层项，约 ${lastPlanSize} MB（自动备份配置/存档：${backupChk.checked ? "已开启，推荐" : "已关闭"}）`;
    }
  });
  loaderChk.addEventListener("change", () => {
    if (!clearing && previewTarget && !previewActions.classList.contains("hidden") && !modal.classList.contains("hidden")) {
      void openPreview(previewTarget);
    }
  });

  document.getElementById("btn-clear-all-mods")!.addEventListener("click", () => {
    const target = inputVals().target.trim();
    if (!target) {
      setStatus("请先在上方选择有效的安装目录");
      return;
    }
    void openPreview(target);
  });

  const openSub = async (sub: string) => {
    if (!previewTarget) return;
    const p = previewTarget.replace(/[\\/]+$/, "") + "\\" + sub;
    try { await invoke("open_folder", { path: p }); }
    catch (e) { setStatus(`目录可能尚未创建：${p}（${e}）`); }
  };
  document.getElementById("btn-cm-open-plugins")!.addEventListener("click", () => void openSub("plugins"));
  document.getElementById("btn-cm-open-mods")!.addEventListener("click", () => void openSub("mods"));
  openBackupBtn.addEventListener("click", async () => {
    if (!lastBackupDir) return;
    try { await invoke("open_folder", { path: lastBackupDir }); } catch (e) { setStatus(String(e)); }
  });

  confirmBtn.addEventListener("click", async () => {
    if (clearing || !previewTarget) return;
    clearing = true;
    confirmBtn.disabled = true;
    cancelBtn.disabled = true;
    confirmBtn.textContent = "正在备份并清除…";
    try {
      const r = await invoke<ClearModsResp>("clear_all_mods", {
        target: previewTarget, dryRun: false, backup: backupChk.checked, includeLoaders: loaderChk.checked,
      });
      lastBackupDir = r.backupDir || "";
      appendLog(`========== 一键清除所有 Mod：${previewTarget} ==========`);
      appendLog(`[一键清除] 完成：已删除 ${r.deletedItems} 个模组项（${r.fileCount} 个文件，释放约 ${r.sizeMb} MB）${r.clearedState ? "，已重置安装记录" : ""}`);
      if (lastBackupDir) {
        appendLog(`[一键备份] 已自动备份 ${r.backedUp} 个配置/存档文件（含 Modmee .ini/.txt 外观存档）到：${lastBackupDir}`);
      }
      if (r.backupFailed > 0) {
        appendLog(`[一键备份] 注意：有 ${r.backupFailed} 个配置文件备份失败（详见目录权限检查）`);
      }
      if (r.failedTotal > 0) {
        appendLog(`[一键清除] 有 ${r.failedTotal} 项删除失败（可能被游戏或启动器占用，退出后重新清除即可）：`);
        for (const f of r.failed) appendLog(`  · 未删除 ${f}`);
      }
      setStatus(r.failedTotal > 0
        ? `清除完成，但有 ${r.failedTotal} 项被占用未删除（详见运行日志）`
        : `一键清除完成：已删 ${r.deletedItems} 项${lastBackupDir ? "，配置存档已备份" : ""}`);

      previewActions.classList.add("hidden");
      doneActions.classList.remove("hidden");
      confirmBtn.textContent = "确认全部清除";
      summaryEl.textContent = `清除完成：已删除 ${r.deletedItems} 个模组项（释放约 ${r.sizeMb} MB）${r.failedTotal > 0 ? `；另有 ${r.failedTotal} 项被占用未删` : ""}`;
      const lines: string[] = [];
      if (lastBackupDir) {
        lines.push(`已自动备份 ${r.backedUp} 个配置/存档文件到：\n${lastBackupDir}\n（重装后把对应文件拷回原路径即可找回 Modmee 设置等；不需要可手动删除该备份文件夹）`);
      }
      if (r.backupFailed > 0) lines.push(`警告：有 ${r.backupFailed} 个配置文件备份时失败，请检查磁盘空间/权限。`);
      if (r.failed.length > 0) lines.push(`以下项目删除失败（可能被占用）：\n` + r.failed.join("\n"));
      listEl.textContent = lines.join("\n\n") || "所有目标模组文件均已清理干净，安装记录已重置。";
      openBackupBtn.classList.toggle("hidden", !lastBackupDir);

      void scanLocal();
      void refreshUtilityStatus();
    } catch (e) {
      confirmBtn.textContent = "重试清除";
      confirmBtn.disabled = false;
      summaryEl.textContent = `清除出错：${e}`;
      appendLog(`[一键清除] 出错：${e}`);
      setStatus(`一键清除失败: ${e}`);
    } finally {
      clearing = false;
      cancelBtn.disabled = false;
    }
  });

  document.getElementById("btn-cm-close")!.addEventListener("click", close);
  document.getElementById("btn-cm-done-close")!.addEventListener("click", close);
  cancelBtn.addEventListener("click", close);
  modal.addEventListener("mousedown", (e) => { if (e.target === modal) close(); });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !modal.classList.contains("hidden")) close();
  });
}

type BackupItem = { name: string; modifiedMs: number; fileCount: number; bytes: number; files: string[] };
type RestoreResp = { restored: number; skipped: number; failed: string[]; failedTotal: number };

function setupBackupRestoreModal() {
  const modal = document.getElementById("backup-modal")!;
  const targetEl = document.getElementById("br-target")!;
  const listEl = document.getElementById("br-list")!;
  const filesEl = document.getElementById("br-files")!;
  const filterInput = document.getElementById("br-filter") as HTMLInputElement;
  const chkAll = document.getElementById("chk-br-all") as HTMLInputElement;
  const chkOverwrite = document.getElementById("chk-br-overwrite") as HTMLInputElement;
  const countEl = document.getElementById("br-count")!;
  const summaryEl = document.getElementById("br-summary")!;
  const restoreBtn = document.getElementById("btn-br-restore") as HTMLButtonElement;

  let backups: BackupItem[] = [];
  let selectedName = "";
  let checkedSet = new Set<string>();
  let restoring = false;

  const curTarget = () => inputVals().target.trim().replace(/[\\/]+$/, "");

  function visibleFiles(): string[] {
    const q = filterInput.value.trim().toLowerCase();
    const b = backups.find((x) => x.name === selectedName);
    if (!b) return [];
    return q ? b.files.filter((f) => f.toLowerCase().includes(q)) : b.files;
  }

  function syncToolbar() {
    const vis = visibleFiles();
    const checkedVis = vis.filter((f) => checkedSet.has(f)).length;
    chkAll.checked = vis.length > 0 && checkedVis === vis.length;
    countEl.textContent = `已选 ${checkedSet.size} 项`;
  }

  function renderFiles() {
    const vis = visibleFiles();
    filesEl.textContent = "";
    if (vis.length === 0) {
      const d = document.createElement("div");
      d.className = "path-note";
      d.textContent = selectedName ? "没有符合筛选条件的文件。" : "请选择上方的一份备份。";
      filesEl.appendChild(d);
    }
    for (const rel of vis) {
      const lab = document.createElement("label");
      lab.className = "br-file-row";
      const cb = document.createElement("input");
      cb.type = "checkbox";
      cb.checked = checkedSet.has(rel);
      cb.addEventListener("change", () => {
        if (cb.checked) checkedSet.add(rel); else checkedSet.delete(rel);
        syncToolbar();
      });
      const span = document.createElement("span");
      span.textContent = rel;
      lab.appendChild(cb);
      lab.appendChild(span);
      filesEl.appendChild(lab);
    }
    syncToolbar();
  }

  function renderList() {
    listEl.textContent = "";
    for (const b of backups) {
      const row = document.createElement("button");
      row.type = "button";
      row.className = "br-row" + (b.name === selectedName ? " active" : "");
      const left = document.createElement("div");
      left.className = "br-row-main";
      const t1 = document.createElement("div");
      t1.textContent = b.modifiedMs ? new Date(b.modifiedMs).toLocaleString("zh-CN", { hour12: false }) : b.name;
      const t2 = document.createElement("div");
      t2.className = "br-row-sub";
      t2.textContent = b.name;
      left.appendChild(t1);
      left.appendChild(t2);
      const right = document.createElement("span");
      right.className = "br-row-n";
      right.textContent = `${b.fileCount} 个文件 · ${(b.bytes / 1024).toFixed(1)} KB`;
      row.appendChild(left);
      row.appendChild(right);
      row.addEventListener("click", () => {
        selectedName = b.name;
        checkedSet = new Set(b.files);
        summaryEl.textContent = "";
        renderList();
        renderFiles();
      });
      listEl.appendChild(row);
    }
  }

  async function loadBackups() {
    const target = inputVals().target.trim();
    targetEl.textContent = target || "（未设置安装目录）";
    summaryEl.textContent = "";
    restoreBtn.disabled = true;
    try {
      if (!target) throw new Error("请先选择安装目录");
      backups = await invoke<BackupItem[]>("list_cleanup_backups", { target });
      const exists = backups.some((b) => b.name === selectedName);
      selectedName = exists ? selectedName : (backups[0]?.name || "");
      const cur = backups.find((b) => b.name === selectedName);
      checkedSet = new Set(cur ? cur.files : []);
      if (backups.length === 0) {
        listEl.textContent = "";
        const d = document.createElement("div");
        d.className = "path-note";
        d.textContent = "暂无历史备份。执行「一键清除所有 Mod」并勾选「清除前自动备份」后，备份会出现在这里（位置：安装目录\\.bhm-cleanup-backup）。";
        listEl.appendChild(d);
        renderFiles();
        summaryEl.textContent = "没有找到可恢复的备份记录。";
        return;
      }
      renderList();
      renderFiles();
      restoreBtn.disabled = false;
    } catch (e) {
      backups = [];
      listEl.textContent = "";
      renderFiles();
      summaryEl.textContent = `读取备份失败：${e}`;
      setStatus(`读取备份列表失败: ${e}`);
    }
  }

  function openModal() {
    modal.classList.remove("hidden");
    void loadBackups();
  }
  const close = () => {
    if (!restoring) modal.classList.add("hidden");
  };

  document.getElementById("btn-backup-restore")!.addEventListener("click", openModal);
  document.getElementById("btn-cm-restore-entry")!.addEventListener("click", () => {
    document.getElementById("clear-mods-modal")!.classList.add("hidden");
    openModal();
  });
  document.getElementById("btn-br-close")!.addEventListener("click", close);
  document.getElementById("btn-br-cancel")!.addEventListener("click", close);
  modal.addEventListener("mousedown", (e) => { if (e.target === modal) close(); });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !modal.classList.contains("hidden")) close();
  });

  document.getElementById("btn-br-open-dir")!.addEventListener("click", async () => {
    const base = curTarget();
    if (!base) { setStatus("请先选择安装目录"); return; }
    const p = base + "\\.bhm-cleanup-backup";
    try { await invoke("open_folder", { path: p }); }
    catch { setStatus(`备份目录尚未创建：${p}`); }
  });

  filterInput.addEventListener("input", renderFiles);
  chkAll.addEventListener("change", () => {
    for (const f of visibleFiles()) {
      if (chkAll.checked) checkedSet.add(f); else checkedSet.delete(f);
    }
    renderFiles();
  });

  restoreBtn.addEventListener("click", async () => {
    if (restoring || !selectedName) return;
    const files = Array.from(checkedSet);
    if (files.length === 0) {
      summaryEl.textContent = "请先勾选要恢复的文件（或在上方筛选后点「全选当前显示」）。";
      return;
    }
    restoring = true;
    restoreBtn.disabled = true;
    restoreBtn.textContent = "正在恢复…";
    const target = inputVals().target.trim();
    const bname = selectedName;
    try {
      const r = await invoke<RestoreResp>("restore_cleanup_backup", {
        target, backupName: bname, files, overwrite: chkOverwrite.checked,
      });
      appendLog(`========== 恢复备份：${bname} ==========`);
      appendLog(`[恢复备份] 完成：成功恢复 ${r.restored} 个文件，跳过已存在 ${r.skipped} 个，失败 ${r.failedTotal} 个`);
      for (const f of r.failed) appendLog(`  · 恢复失败 ${f}`);
      const lines = [
        `恢复完成：成功写入 ${r.restored} 个文件` + (r.skipped > 0 ? `，跳过已存在文件 ${r.skipped} 个（想覆盖请勾选下方「覆盖」后再点恢复）` : "") + (r.failedTotal > 0 ? `，失败 ${r.failedTotal} 个` : ""),
        r.restored > 0 ? "提示：恢复的是配置/存档文件；若对应 Mod 程序已删，重装一次该 Mod 即可继承这些设置，重启游戏后生效。" : "",
      ].filter(Boolean);
      if (r.failed.length > 0) lines.push(r.failed.join("\n"));
      summaryEl.textContent = lines.join("\n");
      setStatus(`备份恢复完成：成功 ${r.restored} 个，跳过 ${r.skipped} 个，失败 ${r.failedTotal} 个`);
      await scanLocal();
    } catch (e) {
      summaryEl.textContent = `恢复失败：${e}`;
      appendLog(`[恢复备份] 出错：${e}`);
      setStatus(`恢复备份失败: ${e}`);
    } finally {
      restoring = false;
      restoreBtn.disabled = false;
      restoreBtn.textContent = "恢复选中文件";
    }
  });
}

function setupReleaseNotesModal(ver: string) {
  const modal = document.getElementById("notes-modal")!;
  const title = document.getElementById("notes-title")!;
  const chk = document.getElementById("chk-notes-once") as HTMLInputElement;
  const MODE_KEY = "bhm.notesMode";
  const SEEN_KEY = "bhm.notesSeenVer";
  title.textContent = `v${ver} 更新说明`;

  const getMode = (): "always" | "once" => {
    try { return localStorage.getItem(MODE_KEY) === "once" ? "once" : "always"; } catch { return "always"; }
  };
  chk.checked = getMode() === "once";

  const show = () => {
    try { localStorage.setItem(SEEN_KEY, ver); } catch {}
    modal.classList.remove("hidden");
  };
  const close = () => modal.classList.add("hidden");

  document.getElementById("btn-notes-ok")!.addEventListener("click", close);
  document.getElementById("btn-notes-close")!.addEventListener("click", close);
  modal.addEventListener("mousedown", (e) => { if (e.target === modal) close(); });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !modal.classList.contains("hidden")) close();
  });
  chk.addEventListener("change", () => {
    const m = chk.checked ? "once" : "always";
    try { localStorage.setItem(MODE_KEY, m); } catch {}
    setStatus(chk.checked ? "更新说明：已设为只在升级到新版本时自动弹出" : "更新说明：已设为每次打开工具自动弹出");
  });

  document.getElementById("ver-badge")!.addEventListener("click", show);

  setTimeout(() => {
    if (getMode() === "once") {
      let seen = "";
      try { seen = localStorage.getItem(SEEN_KEY) || ""; } catch {}
      if (seen === ver) return;
    }
    show();
  }, 700);
}

function setupMilkTeaModal() {
  const modal = document.getElementById("milktea-modal")!;
  const img = document.getElementById("mt-qr-img") as HTMLImageElement;
  const empty = document.getElementById("mt-qr-empty")!;
  const loading = document.getElementById("mt-qr-loading")!;
  const tip = document.getElementById("mt-source-tip")!;

  const close = () => modal.classList.add("hidden");

  function applyInfo(info: MilkTeaInfo) {
    loading.classList.add("hidden");
    if (info.qr) {
      img.src = info.qr;
      img.classList.remove("hidden");
      empty.classList.add("hidden");
    } else {
      img.removeAttribute("src");
      img.classList.add("hidden");
      empty.classList.remove("hidden");
    }
    tip.textContent = (info.text || "").trim() || "微信扫一扫，请作者喝杯奶茶～";
  }

  async function loadQr() {
    loading.classList.remove("hidden");
    try {
      const info = await invoke<MilkTeaInfo>("get_milk_tea_qr", { proxy: inputVals().proxy });
      applyInfo(info);
    } catch (e) {
      loading.classList.add("hidden");
      img.classList.add("hidden");
      empty.classList.remove("hidden");
      tip.textContent = `收款码加载失败：${String(e)}`;
    }
  }

  document.getElementById("btn-milk-tea")!.addEventListener("click", () => {
    modal.classList.remove("hidden");
    void loadQr();
  });
  document.getElementById("btn-mt-close")!.addEventListener("click", close);
  modal.addEventListener("mousedown", (e) => { if (e.target === modal) close(); });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !modal.classList.contains("hidden")) close();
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

  document.addEventListener("contextmenu", (e) => {
    const el = e.target as HTMLElement | null;
    if (el && el.closest(".log-body, input, textarea")) return;
    e.preventDefault();
  });
}

const TAB_IDS = ["mods", "tools", "resources", "logs", "help"];
let resourcesPage: { onEnter: () => void } | null = null;

function switchToTab(t: string) {
  for (const o of TAB_IDS) {
    document.getElementById(`tab-${o}`)!.classList.toggle("active", o === t);
    document.getElementById(`view-${o}`)!.classList.toggle("hidden", o !== t);
  }
  if (t === "tools") refreshUtilityStatus();
  if (t === "resources") resourcesPage?.onEnter();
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
  renderRows();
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
    renderRows();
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
    const rowActBtn = target.closest<HTMLButtonElement>("[data-row-action]");
    if (rowActBtn) {
      e.stopPropagation();
      if (busy) return;
      const id = rowActBtn.dataset.rowId!;
      const act = rowActBtn.dataset.rowAction;
      if (act === "install" || act === "update") {
        void startInstallForIds([id]);
      } else if (act === "uninstall") {
        const m = modDefs.find((x) => x.id === id);
        pendingUninstallIds = [id];
        document.getElementById("uninstall-modal-text")!.textContent = `即将卸载「${m?.name || id}」。`;
        document.getElementById("uninstall-modal")!.classList.remove("hidden");
      }
      return;
    }
    const rowEl = target.closest<HTMLElement>(".mod-row");
    if (!rowEl) return;
    openDetailDrawer(rowEl.dataset.id!);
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
    document.getElementById("local-modal-target")!.textContent = (m as any)?.type === "installer"
      ? `为「${m?.name || overrideTargetId}」选择含安装程序的本地包（zip 或文件夹）。安装器会自动写入游戏本体目录，一般无需指定本地包`
      : `为勾选的「${m?.name || overrideTargetId}」选择本地压缩包或文件夹`;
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

  document.getElementById("btn-install-main")!.addEventListener("click", () => { void updateAllOutdated(); });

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
    pendingUninstallIds = ids;
    const names = ids.map((id) => modDefs.find((m) => m.id === id)?.name || id);
    const preview = names.slice(0, 8).join("、") + (names.length > 8 ? ` 等 ${names.length} 项` : `（共 ${names.length} 项）`);
    document.getElementById("uninstall-modal-text")!.textContent = `即将卸载 ${preview}。`;
    uninstallModal.classList.remove("hidden");
  });
  document.getElementById("btn-uninstall-cancel")!.addEventListener("click", () => uninstallModal.classList.add("hidden"));
  document.getElementById("btn-uninstall-confirm")!.addEventListener("click", async () => {
    uninstallModal.classList.add("hidden");
    if (busy) return;
    const ids = pendingUninstallIds.length > 0 ? pendingUninstallIds : checkedIds();
    pendingUninstallIds = [];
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
    busyKind = "uninstall";
    activeTaskIds = [...ids];
    setStatus("正在卸载模组，期间操作按钮已暂时锁定…");
    setBusy(true);
    try {
      await invoke("uninstall_mods", { ids, target, proxy, frameworkMode: activeFramework });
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
    setTimeout(() => { void refreshModHeat(); }, 2500);
  });
}

interface SourceItemDto {
  id: string;
  name: string;
  url: string;
  isMain: boolean;
  enabled: boolean;
  modCount?: number | null;
  lastTs?: number;
  error?: string | null;
}

let sourcesCache: SourceItemDto[] = [];
let coverDataMap: Record<string, string> = {};
let coverHydrating = false;

async function hydrateCovers() {
  if (coverHydrating) return;
  const covers: [string, string][] = [];
  for (const m of modDefs) {
    if (m.cover && !coverDataMap[m.cover]) covers.push([m.id, m.cover]);
  }
  if (covers.length === 0) return;
  coverHydrating = true;
  try {
    const res = await invoke<Record<string, string>>("hydrate_covers", { proxy: inputVals().proxy, covers });
    Object.assign(coverDataMap, res || {});
    renderRows();
    if (!document.getElementById("drawer-detail")!.classList.contains("hidden") && detailModId) {
      fillDetailDrawer(detailModId);
    }
  } catch (e) {
    appendLog(`封面图缓存失败（已用备用封面）：${e}`);
  } finally {
    coverHydrating = false;
  }
}

function closeAllDrawers() {
  document.getElementById("drawer-mask")!.classList.add("hidden");
  document.getElementById("drawer-detail")!.classList.add("hidden");
  document.getElementById("drawer-sources")!.classList.add("hidden");
}

function openDrawerOnly(drawerId: string) {
  document.getElementById("drawer-detail")!.classList.toggle("hidden", drawerId !== "drawer-detail");
  document.getElementById("drawer-sources")!.classList.toggle("hidden", drawerId !== "drawer-sources");
  document.getElementById("drawer-mask")!.classList.remove("hidden");
}

function fillDetailDrawer(id: string) {
  const m = modDefs.find((x) => x.id === id);
  if (!m) { closeAllDrawers(); return; }
  const r = rowDisplay(m);
  const cat = categoryOf(m);
  const srcLabel = modSourceLabel(m);
  document.getElementById("dd-title")!.textContent = m.name || m.id;
  const cover = document.getElementById("dd-cover")!;
  cover.className = `dd-cover cover-${modThemeIdx(m.id)}`;
  const wm = escapeHtml(modWatermark(m));
  const coverData = m.cover ? coverDataMap[m.cover] : undefined;
  cover.innerHTML =
    (coverData ? `<img class="mod-cover-img" src="${coverData}" decoding="async" alt="" style="position:absolute;inset:0;width:100%;height:100%;object-fit:cover;z-index:2" />` : "") +
    `<span class="dd-cover-tag" id="dd-cover-tag">${escapeHtml(cat)}</span><span class="dd-cover-watermark" id="dd-cover-watermark" style="position:relative;z-index:1">${wm}</span>`;
  document.getElementById("dd-cat")!.textContent = cat;
  const stEl = document.getElementById("dd-status")!;
  stEl.textContent = r.text;
  stEl.className = "dd-meta-v dd-status-pill " + (r.text === "未安装" ? "dd-pill-dim" : r.text === "可更新" ? "dd-pill-bright" : "dd-pill-rose");
  document.getElementById("dd-type")!.textContent = m.type === "installer" ? "安装程序" : "ZIP 压缩包";
  document.getElementById("dd-loc")!.textContent = r.loc;
  document.getElementById("dd-onl")!.textContent = r.onl;
  document.getElementById("dd-source")!.textContent = srcLabel;
  document.getElementById("dd-desc")!.textContent = (effectiveForMode(m).desc || m.desc || "暂无介绍").trim();

  const favBtn = document.getElementById("btn-dd-fav") as HTMLButtonElement;
  const isFav = Boolean(favMap[m.id]);
  favBtn.textContent = isFav ? "已收藏（点击取消）" : "☆ 收藏此 Mod";
  favBtn.classList.toggle("is-fav", isFav);

  const extra: string[] = [];
  extra.push(`累计热度：${heatOf(m.id)} 次安装`);
  extra.push(`前置分类：${escapeHtml(prereqBadgeInfo(m).label)}`);
  if (m.requires && m.requires.length > 0) {
    const reqNames = m.requires.map((rid) => modDefs.find((x) => x.id === rid)?.name || rid);
    extra.push(`前置依赖：${escapeHtml(reqNames.join("、"))}`);
  }
  if (overrides[m.id]) extra.push(`本地包覆盖：${escapeHtml(overrides[m.id])}`);
  if (m.installer_note) extra.push(`安装说明：${escapeHtml(m.installer_note)}`);
  extra.push(`目标安装目录：${escapeHtml(inputVals().target || "未设置")}`);
  document.getElementById("dd-extra")!.innerHTML = extra.map((s) => `<div>${s}</div>`).join("");

  const installBtn = document.getElementById("btn-dd-install") as HTMLButtonElement;
  const canInstall = r.loc === "未安装" || r.text === "可更新";
  const ddTargeted = busy && activeTaskIds.includes(m.id);
  installBtn.style.display = canInstall || ddTargeted ? "" : "none";
  if (busy) {
    installBtn.innerHTML = `<span class="btn-spinner"></span><span>${busyKind === "uninstall" ? "卸载中…" : "安装更新中…"}</span>`;
  } else {
    installBtn.textContent = r.text === "可更新" ? "更新此 Mod" : "安装此 Mod";
  }
  installBtn.disabled = busy || utilBusy;
  const ddUnBtn = document.getElementById("btn-dd-uninstall") as HTMLButtonElement;
  ddUnBtn.disabled = r.loc === "未安装" || busy || utilBusy;
  ddUnBtn.textContent = ddTargeted && busyKind === "uninstall" ? "卸载中…" : "卸载此 Mod";
  (document.getElementById("btn-dd-open-page") as HTMLButtonElement).disabled = !m.project_url;
}

function openDetailDrawer(id: string) {
  detailModId = id;
  fillDetailDrawer(id);
  openDrawerOnly("drawer-detail");
}

function formatSourceTime(ts?: number) {
  if (!ts) return "—";
  const d = new Date(ts * 1000);
  return `${d.getMonth() + 1}月${d.getDate()}日 ${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

function showSourceMsg(text: string, kind: "ok" | "err" | "info") {
  const el = document.getElementById("src-test-msg")!;
  el.textContent = text;
  el.className = `src-test-msg ${kind === "ok" ? "ok" : kind === "err" ? "err" : ""}`;
}

async function refreshSourceDrawer() {
  try {
    const list = await invoke<SourceItemDto[]>("sources_get");
    sourcesCache = list;
    const box = document.getElementById("src-list")!;
    box.innerHTML = list.map((s) => {
      const countText = s.modCount === null || s.modCount === undefined ? "—" : String(s.modCount);
      const btns = `<button type="button" class="btn btn-dark btn-xs" data-src-reload="${escapeHtml(s.id)}">重新读取</button>` +
        (s.isMain ? "" : `<button type="button" class="btn btn-dark btn-xs" data-src-edit="${escapeHtml(s.id)}">编辑</button><button type="button" class="btn btn-dark btn-xs btn-danger-text" data-src-remove="${escapeHtml(s.id)}">移除</button>`);
      return `<div class="src-item-card">
        <div class="src-item-head">
          <div style="min-width:0">
            <div class="src-item-name"><span style="display:inline-block;width:8px;height:8px;border-radius:50%;background:${s.enabled ? "#f5c542" : "#6e5c8c"};margin-right:6px"></span>${escapeHtml(s.name)}${s.isMain ? "（默认源）" : ""}</div>
            <div class="src-item-url">${escapeHtml(s.url)}</div>
          </div>
          <button type="button" class="src-toggle ${s.enabled ? "on" : ""}" data-src-toggle="${escapeHtml(s.id)}" ${s.isMain ? "disabled" : ""} title="${s.isMain ? "默认源始终启用" : s.enabled ? "点击停用此来源" : "点击启用此来源"}"></button>
        </div>
        <div class="src-item-meta">JSON 清单 · 模组：${countText} · 上次读取：${formatSourceTime(s.lastTs)}</div>
        ${s.error ? `<div class="src-item-err">${escapeHtml(s.error)}</div>` : ""}
        <div class="src-item-btns">${btns}</div>
      </div>`;
    }).join("");
  } catch (e) {
    appendLog(`读取来源列表失败: ${e}`);
  }
}

function resetSourceForm() {
  (document.getElementById("src-new-url") as HTMLInputElement).value = "";
  (document.getElementById("src-new-name") as HTMLInputElement).value = "";
  editingSourceId = "";
  (document.getElementById("btn-src-add") as HTMLButtonElement).textContent = "添加来源";
}

function chooseLocalOverrideForId(id: string) {
  const m = modDefs.find((x) => x.id === id);
  overrideTargetId = id;
  document.getElementById("local-modal-target")!.textContent = `为「${m?.name || id}」选择本地压缩包或文件夹`;
  document.getElementById("local-modal")!.classList.remove("hidden");
}

let cardSize: "s" | "m" | "l" = (() => {
  try {
    const v = localStorage.getItem("bhm.cardSize");
    return v === "s" || v === "l" || v === "m" ? v : "m";
  } catch { return "m"; }
})();

function applyCardSize() {
  const grid = document.getElementById("mod-grid");
  if (grid) {
    const minW = cardSize === "s" ? "198px" : cardSize === "l" ? "318px" : "248px";
    grid.style.gridTemplateColumns = `repeat(auto-fill, minmax(${minW}, 1fr))`;
  }
  document.querySelectorAll<HTMLButtonElement>("#card-size-seg .size-btn").forEach((b) => {
    b.classList.toggle("active", b.dataset.size === cardSize);
  });
}

function bindMarketActions() {
  applyCardSize();
  document.getElementById("card-size-seg")!.addEventListener("click", (e) => {
    const btn = (e.target as HTMLElement).closest<HTMLButtonElement>(".size-btn");
    if (!btn) return;
    const v = btn.dataset.size;
    if (v !== "s" && v !== "m" && v !== "l") return;
    cardSize = v;
    try { localStorage.setItem("bhm.cardSize", cardSize); } catch {}
    applyCardSize();
  });
  document.getElementById("btn-toggle-net")!.addEventListener("click", () => {
    const row = document.getElementById("net-extra-row")!;
    const hidden = row.classList.toggle("hidden");
    (document.getElementById("btn-toggle-net") as HTMLButtonElement).textContent = hidden ? "网络/清单 ▾" : "网络/清单 ▴";
  });

  document.getElementById("input-mod-search")!.addEventListener("input", (e) => {
    searchQuery = (e.target as HTMLInputElement).value;
    renderRows();
  });
  for (const id of ["ndrop-cat", "ndrop-sort"]) {
    document.getElementById(`${id}-btn`)!.addEventListener("click", (e) => {
      e.stopPropagation();
      const isOpen = !document.getElementById(`${id}-menu`)!.classList.contains("hidden");
      closeAllNiceDrops();
      if (!isOpen) {
        renderNiceDropMenus();
        document.getElementById(id)!.classList.add("open");
        document.getElementById(`${id}-menu`)!.classList.remove("hidden");
      }
    });
    document.getElementById(`${id}-menu`)!.addEventListener("click", (e) => {
      e.stopPropagation();
      const item = (e.target as HTMLElement).closest<HTMLButtonElement>(".ndrop-item");
      if (!item) return;
      if (id === "ndrop-cat") activeCategory = item.dataset.val || "";
      else sortBy = item.dataset.val || "default";
      closeAllNiceDrops();
      renderRows();
    });
  }

  document.querySelectorAll<HTMLButtonElement>(".fw-mode-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      const nextFw = btn.dataset.fw === "vicehook" ? "vicehook" : "vise";
      if (activeFramework === nextFw && !onlyStandalone) return;
      activeFramework = nextFw;
      onlyStandalone = false;
      try { localStorage.setItem("bhm.frameworkMode", activeFramework); } catch {}
      renderRows();
      setStatus(`前置模式：${activeFramework === "vicehook" ? "ViceHook" : "VISE"}（显示该生态模组与独立模组，共 ${visibleRows().length} 项）`);
      void scanLocal();
    });
  });
  document.getElementById("btn-fw-standalone")!.addEventListener("click", () => {
    onlyStandalone = !onlyStandalone;
    renderRows();
    setStatus(onlyStandalone ? `只看独立模组：不需要 VISE / ViceHook 前置（${visibleRows().length} 项）` : `返回前置模式：${activeFramework === "vicehook" ? "ViceHook" : "VISE"}`);
  });
  document.addEventListener("click", (e) => {
    if (!(e.target as HTMLElement).closest(".ndrop")) closeAllNiceDrops();
  });
  document.getElementById("btn-view-mode")!.addEventListener("click", () => {
    modViewMode = modViewMode === "grid" ? "list" : "grid";
    try { localStorage.setItem("bhm.modViewMode", modViewMode); } catch {}
    renderRows();
  });

  document.getElementById("source-pills")!.addEventListener("click", (e) => {
    const btn = (e.target as HTMLElement).closest<HTMLButtonElement>(".source-pill");
    if (!btn) return;
    activeSource = btn.dataset.source || "";
    renderRows();
  });

  document.getElementById("mod-grid")!.addEventListener("click", (e) => {
    const target = e.target as HTMLElement;
    const favBtn = target.closest<HTMLButtonElement>("[data-fav-id]");
    if (favBtn) {
      e.stopPropagation();
      toggleFavorite(favBtn.dataset.favId!);
      return;
    }
    const actionBtn = target.closest<HTMLButtonElement>("[data-card-action]");
    if (actionBtn) {
      e.stopPropagation();
      if (busy) return;
      const id = actionBtn.dataset.id!;
      const action = actionBtn.dataset.cardAction;
      if (action === "install" || action === "update") {
        void startInstallForIds([id]);
      } else if (action === "uninstall") {
        const m = modDefs.find((x) => x.id === id);
        pendingUninstallIds = [id];
        document.getElementById("uninstall-modal-text")!.textContent = `即将卸载「${m?.name || id}」。`;
        document.getElementById("uninstall-modal")!.classList.remove("hidden");
      }
      return;
    }
    const card = target.closest<HTMLElement>(".mod-card");
    if (card && card.dataset.cardId) {
      openDetailDrawer(card.dataset.cardId);
    }
  });

  document.getElementById("drawer-mask")!.addEventListener("click", closeAllDrawers);
  document.getElementById("btn-dd-close")!.addEventListener("click", closeAllDrawers);
  document.getElementById("btn-ds-close")!.addEventListener("click", closeAllDrawers);
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") { closeAllDrawers(); closeAllNiceDrops(); }
  });

  document.getElementById("btn-dd-install")!.addEventListener("click", () => {
    const id = detailModId;
    if (!id || busy) return;
    checkedMap[id] = true;
    closeAllDrawers();
    void startInstallForIds([id]);
  });
  document.getElementById("btn-dd-local-pkg")!.addEventListener("click", () => {
    if (detailModId) void chooseLocalOverrideForId(detailModId);
  });
  document.getElementById("btn-dd-fav")!.addEventListener("click", () => {
    if (detailModId) toggleFavorite(detailModId);
  });
  document.getElementById("btn-dd-open-page")!.addEventListener("click", async () => {
    const m = modDefs.find((x) => x.id === detailModId);
    if (!m?.project_url) { setStatus("该模组暂无项目页面地址"); return; }
    try { await invoke("open_url", { url: m.project_url }); } catch (e) { setStatus(String(e)); }
  });
  document.getElementById("btn-dd-uninstall")!.addEventListener("click", () => {
    if (busy || !detailModId) return;
    const m = modDefs.find((x) => x.id === detailModId);
    pendingUninstallIds = [detailModId];
    document.getElementById("uninstall-modal-text")!.textContent = `即将卸载「${m?.name || detailModId}」。`;
    document.getElementById("uninstall-modal")!.classList.remove("hidden");
    closeAllDrawers();
  });

  document.getElementById("btn-manage-sources")!.addEventListener("click", () => {
    resetSourceForm();
    openDrawerOnly("drawer-sources");
    void refreshSourceDrawer();
  });

  document.getElementById("btn-src-test")!.addEventListener("click", async () => {
    const url = (document.getElementById("src-new-url") as HTMLInputElement).value.trim();
    showSourceMsg("正在测试来源连接…", "info");
    try {
      const r = await invoke<{ ok: boolean; modCount: number }>("source_test", { proxy: inputVals().proxy, url });
      showSourceMsg(`测试通过：成功读取到 ${r.modCount} 个模组`, "ok");
    } catch (e) {
      showSourceMsg(`测试失败：${e}`, "err");
    }
  });

  document.getElementById("btn-src-add")!.addEventListener("click", async () => {
    const url = (document.getElementById("src-new-url") as HTMLInputElement).value.trim();
    const name = (document.getElementById("src-new-name") as HTMLInputElement).value.trim();
    try {
      if (editingSourceId) {
        await invoke("sources_edit", { id: editingSourceId, url, name });
        showSourceMsg("来源已更新，正在重新加载合并模组…", "ok");
      } else {
        await invoke("sources_add", { url, name });
        showSourceMsg("来源已添加，正在读取模组…", "ok");
      }
      resetSourceForm();
      await loadAll();
      await refreshSourceDrawer();
    } catch (e) {
      showSourceMsg(`保存来源失败：${e}`, "err");
    }
  });

  document.getElementById("btn-src-default")!.addEventListener("click", async () => {
    const defaultUrl = "https://bighead-mods-1332.oss-cn-beijing.aliyuncs.com/manifest.json";
    (document.getElementById("input-manifest") as HTMLInputElement).value = defaultUrl;
    resetSourceForm();
    await saveSettings();
    await loadAll();
    await refreshSourceDrawer();
    showSourceMsg("已恢复官方默认国内 OSS 清单地址", "ok");
  });

  document.getElementById("src-list")!.addEventListener("click", async (e) => {
    const target = e.target as HTMLElement;
    const toggleBtn = target.closest<HTMLButtonElement>("[data-src-toggle]");
    const reloadBtn = target.closest<HTMLButtonElement>("[data-src-reload]");
    const editBtn = target.closest<HTMLButtonElement>("[data-src-edit]");
    const removeBtn = target.closest<HTMLButtonElement>("[data-src-remove]");
    try {
      if (toggleBtn && toggleBtn.dataset.srcToggle) {
        const s = sourcesCache.find((x) => x.id === toggleBtn.dataset.srcToggle);
        if (!s || s.isMain) return;
        await invoke("sources_set_enabled", { id: s.id, enabled: !s.enabled });
        await loadAll();
        await refreshSourceDrawer();
      } else if (reloadBtn && reloadBtn.dataset.srcReload) {
        await loadAll();
        await refreshSourceDrawer();
        showSourceMsg("已重新读取所有启用的来源", "ok");
      } else if (editBtn && editBtn.dataset.srcEdit) {
        const s = sourcesCache.find((x) => x.id === editBtn.dataset.srcEdit);
        if (!s || s.isMain) return;
        (document.getElementById("src-new-url") as HTMLInputElement).value = s.url;
        (document.getElementById("src-new-name") as HTMLInputElement).value = s.name;
        editingSourceId = s.id;
        (document.getElementById("btn-src-add") as HTMLButtonElement).textContent = "保存修改";
        showSourceMsg(`正在编辑来源「${s.name}」，改完后点上方「保存修改」`, "info");
        document.getElementById("src-new-url")!.scrollIntoView({ behavior: "smooth", block: "center" });
      } else if (removeBtn && removeBtn.dataset.srcRemove) {
        const id = removeBtn.dataset.srcRemove;
        await invoke("sources_remove", { id });
        if (editingSourceId === id) resetSourceForm();
        await loadAll();
        await refreshSourceDrawer();
        showSourceMsg("来源已移除", "ok");
      }
    } catch (err) {
      showSourceMsg(`操作来源失败：${err}`, "err");
    }
  });
}

async function init() {
  const logoImg = document.getElementById("brand-logo") as HTMLImageElement;
  logoImg.src = logoUrl;
  logoImg.style.display = "block";

  setupWindowControls();
  setupMilkTeaModal();
  setupClearModsModal();
  setupBackupRestoreModal();
  setupTabs();
  resourcesPage = setupResourcesPage({
    proxy: () => inputVals().proxy,
    status: setStatus,
    log: appendLog,
    showNetSettings: () => {
      switchToTab("mods");
      document.getElementById("net-extra-row")?.classList.remove("hidden");
      setStatus("请在「网络/清单」里填写代理；获取资源页读取版本与下载都会跟随该设置");
    },
  });
  setupUiEvents();
  bindUtilityActions();
  bindLogPageActions();
  bindMarketActions();
  await setupBackendListeners();

  try {
    const ver = await invoke<string>("app_version");
    document.getElementById("ver-badge")!.textContent = `v${ver}`;
    setupReleaseNotesModal(ver);
  } catch {
    setupReleaseNotesModal("0.4.24");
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
