import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import logoUrl from "./assets/logo.png";
import "./styles.css";

const win = getCurrentWindow();

interface ModRow {
  id: string;
  name: string;
  local: string;
  online: string;
  src: string;
  status: string;
  checked: boolean;
}

const rows: ModRow[] = [
  { id: "vise", name: "VISE", local: "0.9.10", online: "v1.1.0", src: "在线下载", status: "可更新", checked: true },
  { id: "modmee", name: "Modmee 角色编辑器", local: "0.43.1", online: "v0.43.4", src: "在线下载", status: "可更新", checked: true },
  { id: "modmee-zh-cn", name: "Modmee 简体中文语言包", local: "2641 条", online: "2641", src: "在线下载", status: "已安装", checked: true },
  { id: "visf-port", name: "VISF-Port 亲密框架(含 intimacy 动画包)", local: "1.0.0", online: "1.0.0", src: "本地包就绪", status: "已是最新", checked: true },
  { id: "allgarages99", name: "AllGarages99 (车库)", local: "v1.0.4", online: "v1.0.4", src: "在线下载", status: "已是最新", checked: false },
  { id: "extendedshops", name: "ExtendedShops (商店扩充)", local: "1.3.2", online: "v1.3.4", src: "在线下载", status: "可更新", checked: false },
  { id: "viceliving", name: "ViceLiving + Link", local: "v1.21", online: "v1.23", src: "在线下载", status: "可更新", checked: false },
  { id: "homestead", name: "Homestead (房产/车库)", local: "0.4.0", online: "v0.5.2", src: "在线下载", status: "可更新", checked: false },
  { id: "x3gps", name: "x3GPS 地图增强", local: "0.3.3", online: "v0.4.0", src: "在线下载", status: "可更新", checked: false },
  { id: "phone-kit", name: "PhoneKit 手机工具", local: "0.3.0", online: "v0.3.0", src: "在线下载", status: "已是最新", checked: false },
];

let currentFilter = "全部";
let selectedIds = new Set<string>();
let forceReinstall = false;

function setStatus(msg: string) {
  document.getElementById("status-text")!.textContent = msg;
}

function visibleRows(): ModRow[] {
  if (currentFilter === "已勾选") return rows.filter((r) => r.checked);
  if (currentFilter === "可更新") {
    return rows.filter((r) => r.status === "可更新");
  }
  return rows;
}

function renderHead() {
  const cols = ["安装", "Mod 名称", "本地版本", "上线版本", "来源", "状态"];
  document.getElementById("list-head")!.innerHTML = cols.map((c) => `<div>${c}</div>`).join("");
}

function renderRows() {
  const body = document.getElementById("list-body")!;
  const list = visibleRows();
  if (list.length === 0) {
    body.innerHTML = `<div class="empty-tip">当前筛选下没有 Mod</div>`;
    return;
  }
  body.innerHTML = list
    .map((r) => {
      const cls = [
        "mod-row",
        selectedIds.has(r.id) ? "selected" : "",
      ].filter(Boolean).join(" ");
      const stCls = r.status === "已是最新" || r.status === "已安装" ? "st-ok" : r.status === "可更新" ? "st-upd" : "st-dim";
      return `<div class="${cls}" data-id="${r.id}">
        <div><span class="checkbox ${r.checked ? "checked" : ""}" data-check="${r.id}"></span></div>
        <div class="cell-name" title="${r.name}">${r.name}</div>
        <div>${r.local}</div>
        <div>${r.online}</div>
        <div>${r.src}</div>
        <div class="cell-status ${stCls}">${r.status}</div>
      </div>`;
    })
    .join("");
}

function setupWindowControls() {
  document.getElementById("btn-min")!.addEventListener("click", () => win.minimize());
  document.getElementById("btn-max")!.addEventListener("click", () => win.toggleMaximize());
  document.getElementById("btn-close")!.addEventListener("click", () => win.close());

  const topbar = document.getElementById("topbar")!;
  topbar.addEventListener("mousedown", (e) => {
    const target = e.target as HTMLElement;
    if (e.button !== 0) return;
    // 点在按钮或导航胶囊内部不触发拖动
    if (target.closest("button") || target.closest(".nav-pill")) return;
    e.preventDefault();
    win.startDragging();
  });
  topbar.addEventListener("dblclick", (e) => {
    const target = e.target as HTMLElement;
    if (target.closest("button") || target.closest(".nav-pill")) return;
    win.toggleMaximize();
  });

  const grip = document.getElementById("resize-grip")!;
  grip.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    win.startResizeDragging("SouthEast");
  });

  document.addEventListener("contextmenu", (e) => e.preventDefault());
}

function setupTabs() {
  const modsBtn = document.getElementById("tab-mods")!;
  const helpBtn = document.getElementById("tab-help")!;
  const viewMods = document.getElementById("view-mods")!;
  const viewHelp = document.getElementById("view-help")!;

  modsBtn.addEventListener("click", () => {
    modsBtn.classList.add("active");
    helpBtn.classList.remove("active");
    viewMods.classList.remove("hidden");
    viewHelp.classList.add("hidden");
  });
  helpBtn.addEventListener("click", () => {
    helpBtn.classList.add("active");
    modsBtn.classList.remove("active");
    viewHelp.classList.remove("hidden");
    viewMods.classList.add("hidden");
  });
}

function setupListEvents() {
  renderHead();
  renderRows();

  const body = document.getElementById("list-body")!;
  body.addEventListener("click", (e) => {
    const target = e.target as HTMLElement;
    const rowEl = target.closest<HTMLElement>(".mod-row");
    if (!rowEl) return;
    const id = rowEl.dataset.id!;
    const row = rows.find((r) => r.id === id)!;

    if (target.closest(".checkbox")) {
      row.checked = !row.checked;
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
    const rowEl = target.closest<HTMLElement>(".mod-row");
    if (!rowEl) return;
    const id = rowEl.dataset.id!;
    if (target.closest(".checkbox")) return; // 单击已处理
    const row = rows.find((r) => r.id === id)!;
    row.checked = !row.checked;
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
    rows.forEach((r) => (r.checked = true));
    renderRows();
  });
  document.getElementById("btn-uncheck-all")!.addEventListener("click", () => {
    rows.forEach((r) => (r.checked = false));
    renderRows();
  });
  document.getElementById("switch-force")!.addEventListener("click", () => {
    forceReinstall = !forceReinstall;
    document.getElementById("switch-force")!.classList.toggle("on", forceReinstall);
    setStatus(forceReinstall ? "已开启强制重装" : "已关闭强制重装");
  });

  document.getElementById("btn-refresh-list")!.addEventListener("click", () => {
    setStatus("正在刷新清单…（后端清单模块下一步接入）");
    setTimeout(() => setStatus("清单已刷新（UI 预览数据）"), 700);
  });
  document.getElementById("btn-refresh-ver")!.addEventListener("click", () => {
    setStatus("正在查询官方最新版本…（后端版本查询模块下一步接入）");
  });
  document.getElementById("btn-browse")!.addEventListener("click", () => {
    (document.getElementById("input-target") as HTMLInputElement).focus();
    setStatus("下一步接入系统目录选择对话框（Tauri dialog 插件）");
  });
  document.getElementById("btn-local-pkg")!.addEventListener("click", () => {
    setStatus("下一步接入本地 zip/文件夹选择对话框");
  });
  document.getElementById("btn-clear-override")!.addEventListener("click", () => {
    setStatus("已清除选中项的本地包覆盖（预览）");
  });
  document.getElementById("btn-install-checked")!.addEventListener("click", () => {
    const n = rows.filter((r) => r.checked).length;
    setStatus(`将安装勾选的 ${n} 个 Mod（安装引擎接入后启用）`);
  });
  document.getElementById("btn-install-main")!.addEventListener("click", () => {
    const n = selectedIds.size || rows.filter((r) => r.checked).length;
    setStatus(`将安装/更新 ${n} 个 Mod（安装引擎接入后启用）`);
  });

  document.addEventListener("keydown", (e) => {
    if (e.code === "Space" && document.activeElement?.tagName !== "INPUT") {
      if (selectedIds.size > 0) {
        e.preventDefault();
        rows.forEach((r) => {
          if (selectedIds.has(r.id)) r.checked = !r.checked;
        });
        renderRows();
      }
    }
  });
}

async function init() {
  const logoImg = document.getElementById("brand-logo") as HTMLImageElement;
  logoImg.src = logoUrl;
  logoImg.style.display = "block";

  setupWindowControls();
  setupTabs();
  setupListEvents();

  try {
    const ver = await invoke<string>("app_version");
    document.getElementById("ver-badge")!.textContent = `v${ver}`;
  } catch {
    // keep fallback version text
  }
}

init();
