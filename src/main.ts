import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import logoUrl from "./assets/logo.png";
import "./styles.css";

const win = getCurrentWindow();

interface ModDef {
  id: string;
  name?: string;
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

let modDefs: ModDef[] = [];
let checkedMap: Record<string, boolean> = {};
let localVersions: Record<string, string> = {};
let onlineVersions: Record<string, string> = {};
let sourcesMap: Record<string, string> = {};
let overrides: Record<string, string> = {};
let currentFilter = "全部";
let selectedIds = new Set<string>();
let forceReinstall = false;
let busy = false;
let logCollapsed = false;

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

function renderHead() {
  const cols = ["安装", "Mod 名称", "本地版本", "上线版本", "来源", "状态"];
  document.getElementById("list-head")!.innerHTML = cols.map((c) => `<div>${c}</div>`).join("");
}

function renderRows() {
  const body = document.getElementById("list-body")!;
  const scrollTop = body.scrollTop;
  const list = visibleRows();
  if (list.length === 0) {
    body.innerHTML = `<div class="empty-tip">${modDefs.length === 0 ? "正在加载清单…" : "当前筛选下没有 Mod"}</div>`;
    return;
  }
  body.innerHTML = list
    .map((r) => {
      const cls = ["mod-row", selectedIds.has(r.id) ? "selected" : ""].filter(Boolean).join(" ");
      const name = escapeHtml(r.name || r.id) + (overrides[r.id] ? " ✓" : "");
      return `<div class="${cls}" data-id="${r.id}">
        <div><span class="checkbox ${r.checked ? "checked" : ""}" data-check="${r.id}"></span></div>
        <div class="cell-name" title="${escapeHtml(name)}">${name}</div>
        <div title="${escapeHtml(r.loc)}">${escapeHtml(r.loc)}</div>
        <div title="${escapeHtml(r.onl)}">${escapeHtml(r.onl)}</div>
        <div>${escapeHtml(r.src)}</div>
        <div class="cell-status ${r.cls}">${r.text}</div>
      </div>`;
    })
    .join("");
  body.scrollTop = scrollTop;
}

function appendLog(msg: string) {
  const box = document.getElementById("log-body")!;
  const time = new Date().toLocaleTimeString("zh-CN", { hour12: false });
  const line = document.createElement("div");
  line.className = "log-line";
  line.textContent = `[${time}] ${msg}`;
  box.appendChild(line);
  while (box.children.length > 500) box.removeChild(box.firstChild!);
  box.scrollTop = box.scrollHeight;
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
        checkedMap[m.id] = m.default_checked !== undefined ? Boolean(m.default_checked) : true;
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
    await scanLocal();
    await refreshOnline(false);
  } catch (e) {
    setStatus(`清单加载失败: ${e}`);
    appendLog(`清单加载失败: ${e}`);
  }
}

async function startInstall(allCheckedMode: boolean) {
  if (busy) {
    setStatus("已有安装任务正在执行，请稍候…");
    return;
  }
  const { target, proxy } = inputVals();
  let ids: string[];
  if (allCheckedMode) {
    ids = modDefs.filter((m) => checkedMap[m.id]).map((m) => m.id);
  } else {
    const sels = selectedIds;
    ids = sels.size > 0 ? modDefs.filter((m) => sels.has(m.id)).map((m) => m.id) : modDefs.filter((m) => checkedMap[m.id]).map((m) => m.id);
  }
  if (ids.length === 0) {
    setStatus("没有勾选任何 Mod");
    return;
  }
  if (!target) {
    setStatus("请先在上方「安装目录」选择启动器所在文件夹");
    document.getElementById("input-target")?.focus();
    return;
  }

  await saveSettings();
  setLogExpanded(true);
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
  const b1 = document.getElementById("btn-install-checked") as HTMLButtonElement;
  const b2 = document.getElementById("btn-install-main") as HTMLButtonElement;
  b1.disabled = b;
  b2.disabled = b;
  if (b) b2.textContent = "安装中…";
  else b2.textContent = "▶  安装/更新选中";
}

function setLogExpanded(expanded: boolean) {
  logCollapsed = !expanded;
  const card = document.getElementById("log-card")!;
  card.classList.toggle("collapsed", logCollapsed);
  document.getElementById("btn-log-toggle")!.textContent = logCollapsed ? "展开" : "收起";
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

function setupTabs() {
  const tabs = ["mods", "tools", "help"];
  for (const t of tabs) {
    document.getElementById(`tab-${t}`)!.addEventListener("click", () => {
      for (const o of tabs) {
        document.getElementById(`tab-${o}`)!.classList.toggle("active", o === t);
        document.getElementById(`view-${o}`)!.classList.toggle("hidden", o !== t);
      }
      if (t === "tools") refreshUtilityStatus();
    });
  }
}

interface UtilityStatus {
  larpExe: string;
  f10ZhActive: boolean;
  origDir: string;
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

async function refreshUtilityStatus() {
  const target = inputVals().target;
  try {
    const st = await invoke<UtilityStatus>("utility_status", { target });
    setBadge("st-f10-mode", st.f10ZhActive ? "已开启中文核心" : "当前原版英文核心", st.f10ZhActive ? "b-green" : "b-dim");
    document.getElementById("tools-larp-path")!.textContent = `当前启动器核心：${st.larpExe || "未配置"}`;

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
  body.addEventListener("click", (e) => {
    const target = e.target as HTMLElement;
    const rowEl = target.closest<HTMLElement>(".mod-row");
    if (!rowEl) return;
    const id = rowEl.dataset.id!;
    if (target.closest(".checkbox")) {
      checkedMap[id] = !checkedMap[id];
      renderRows();
      return;
    }
    if (e.ctrlKey) {
      if (selectedIds.has(id)) selectedIds.delete(id);
      else selectedIds.add(id);
    } else {
      selectedIds = new Set([id]);
    }
    renderRows();
  });

  body.addEventListener("dblclick", (e) => {
    const target = e.target as HTMLElement;
    if (target.closest(".checkbox")) return;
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
      const dir = await invoke<string | null>("pick_folder");
      if (dir) {
        (document.getElementById("input-target") as HTMLInputElement).value = dir;
        await saveSettings();
        setStatus(`已选择安装目录: ${dir}`);
        await scanLocal();
      }
    } catch (e) {
      appendLog(`目录选择失败: ${e}`);
    }
  });

  document.getElementById("btn-refresh-list")!.addEventListener("click", () => loadAll());
  document.getElementById("btn-refresh-ver")!.addEventListener("click", () => refreshOnline(true));

  for (const id of ["input-target", "input-proxy", "input-manifest"]) {
    document.getElementById(id)!.addEventListener("change", async () => {
      await saveSettings();
      if (id !== "input-manifest") await scanLocal();
    });
  }

  document.getElementById("input-manifest")!.addEventListener("keydown", (e) => {
    if ((e as KeyboardEvent).key === "Enter") loadAll();
  });

  // Local package override modal
  const modal = document.getElementById("local-modal")!;
  document.getElementById("btn-local-pkg")!.addEventListener("click", () => {
    if (selectedIds.size === 0) {
      setStatus("请先在列表中点击选中一行，再指定本地包");
      return;
    }
    const firstId = [...selectedIds][0];
    const m = modDefs.find((x) => x.id === firstId);
    document.getElementById("local-modal-target")!.textContent = `为「${m?.name || firstId}」选择本地压缩包或文件夹`;
    modal.classList.remove("hidden");
  });
  document.getElementById("modal-cancel")!.addEventListener("click", () => modal.classList.add("hidden"));

  async function applyLocalOverride(kind: "zip" | "dir") {
    modal.classList.add("hidden");
    const id = [...selectedIds][0];
    if (!id) return;
    try {
      const path = kind === "zip" ? await invoke<string | null>("pick_zip_file") : await invoke<string | null>("pick_folder");
      if (!path) return;
      overrides = await invoke<Record<string, string>>("set_override", { id, path });
      appendLog(`已为 ${id} 指定本地包: ${path}`);
      setStatus(`已为选中项指定本地包`);
      renderRows();
      await scanLocal();
    } catch (e) {
      appendLog(`指定本地包失败: ${e}`);
    }
  }
  document.getElementById("modal-pick-zip")!.addEventListener("click", () => applyLocalOverride("zip"));
  document.getElementById("modal-pick-dir")!.addEventListener("click", () => applyLocalOverride("dir"));

  document.getElementById("btn-clear-override")!.addEventListener("click", async () => {
    if (selectedIds.size === 0) {
      setStatus("请先点击选中要清除本地覆盖的行");
      return;
    }
    try {
      overrides = await invoke<Record<string, string>>("clear_overrides", { ids: [...selectedIds] });
      setStatus("已清除选中项的本地包覆盖");
      renderRows();
      await scanLocal();
    } catch (e) {
      appendLog(`清除覆盖失败: ${e}`);
    }
  });

  document.getElementById("btn-install-checked")!.addEventListener("click", () => startInstall(true));
  document.getElementById("btn-install-main")!.addEventListener("click", () => startInstall(false));

  document.getElementById("btn-log-clear")!.addEventListener("click", () => {
    document.getElementById("log-body")!.innerHTML = "";
  });
  document.getElementById("btn-log-toggle")!.addEventListener("click", () => setLogExpanded(logCollapsed));

  document.addEventListener("keydown", (e) => {
    if (e.code === "Space" && document.activeElement?.tagName !== "INPUT" && document.activeElement?.tagName !== "BUTTON") {
      if (selectedIds.size > 0) {
        e.preventDefault();
        modDefs.forEach((m) => {
          if (selectedIds.has(m.id)) checkedMap[m.id] = !checkedMap[m.id];
        });
        renderRows();
      }
    }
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
}

init();
