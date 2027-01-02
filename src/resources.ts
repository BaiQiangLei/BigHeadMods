import { invoke } from "@tauri-apps/api/core";

interface ResourceAsset {
  name: string;
  url: string;
  size: number;
}

interface ResourceRelease {
  tag: string;
  name: string;
  date: string;
  prerelease: boolean;
  pageUrl: string;
  assets: ResourceAsset[];
}

interface ResourceProviderDef {
  id: string;
  title: string;
  badge: string;
  group: "runner" | "archive";
  desc: string;
  note: string;
  pageUrl: string;
}

interface ResourceProviderState {
  status: "idle" | "loading" | "ok" | "error";
  items: ResourceRelease[];
  error: string;
}

interface ResourceDeps {
  proxy: () => string;
  status: (msg: string) => void;
  log: (msg: string) => void;
  showNetSettings: () => void;
}

const PROVIDERS: ResourceProviderDef[] = [
  {
    id: "vc",
    title: "Vodka Continued",
    badge: "运行器",
    group: "runner",
    desc: "Vodka 的持续维护分支（ClemEsBot1）。Windows 选 vodka-continued-win64.zip；带 beta / 预发布标识的版本会单独标记。",
    note: "更新前建议先备份存档与自定义配置。",
    pageUrl: "https://git.gtahub.st/ClemEsBot1/vodka-continued/releases",
  },
  {
    id: "cnf",
    title: "CNF（CNF-Larp 原版）",
    badge: "运行器",
    group: "runner",
    desc: "recklessfish 维护的 CNF-Larp / CNF v2 官方预编译版本，含新版 cnf.exe 构建与早期 larp.zip 包。",
    note: "部分 CNF v2 资产位于官方关联的 cnf-v2 仓库，下载链接以发布接口返回为准。",
    pageUrl: "https://git.gtahub.st/recklessfish/CNF-Larp/releases",
  },
  {
    id: "cnfzh",
    title: "CNF 社区汉化",
    badge: "社区汉化",
    group: "runner",
    desc: "F11 设置菜单简体中文汉化预览包。当前仅适配 CNF v2027.01.01.10.14（cnf-ee424ca0e9），安装前自动核对原版哈希并备份英文版。",
    note: "只替换 CNF 的 cnf.exe，不改游戏本体与存档；安装脚本会生成「恢复英文原版.cmd」。版本不符会拒绝安装。",
    pageUrl: "https://github.com/BaiQiangLei/BigHeadMods/releases/tag/cnf-zh-v1.0.0",
  },
  {
    id: "tequila",
    title: "Tequila 运行器",
    badge: "运行器",
    group: "runner",
    desc: "VODKA 系的 Tequila 分支，通常选 tequila-win64.zip。版本与模组前置关系请结合「模组管理」里的要求判断。",
    note: "下载完成后解压到独立目录，启动器文件名以包内说明为准。",
    pageUrl: "https://github.com/recompdev/tequila/releases",
  },
  {
    id: "lmp",
    title: "LMP（LarpCity）",
    badge: "运行器",
    group: "runner",
    desc: "LMP 通常指 LarpCity 分支运行器。文件名含 amd / arc 的包对应 AMD / Intel Arc；FULL 为完整包，UPDATE 为增量包。",
    note: "请按显卡和官方页面说明选择资产；Linux 包和 SHA256 校验文件已自动隐藏。",
    pageUrl: "https://git.larpcity.xyz/larpcity/larp/releases",
  },
  {
    id: "lmb",
    title: "LMB（Larp More Better）",
    badge: "运行器",
    group: "runner",
    desc: "Larp More Better 运行器。首次安装选完整包；文件名含 drop-in 的小包只用于说明中指定的旧版本升级。",
    note: "完整包体积约 200 MB 以上，下载完成后请解压到独立目录。",
    pageUrl: "https://github.com/larp-more-better/larp-more-better/releases",
  },
  {
    id: "vodka",
    title: "VODKA 原版（已停更）",
    badge: "历史原版",
    group: "archive",
    desc: "skuza 原版 VODKA 的存档发布，最终版本为 v0.9.2。主要用于特定旧环境回退参考。",
    note: "VODKA 原版已停止开发，新项目更建议看 Vodka Continued 或 Tequila。",
    pageUrl: "https://git.gtahub.st/github/git.vodka.build--skuza--vodka/releases",
  },
];

function esc(s: unknown): string {
  return String(s ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function assetKey(url: string) {
  return url;
}

function fmtSize(size: number) {
  if (!size || size <= 0) return "大小以发布源为准";
  if (size >= 1048576) return `${(size / 1048576).toFixed(1)} MB`;
  if (size >= 1024) return `${(size / 1024).toFixed(0)} KB`;
  return `${size} B`;
}

function isDownloadAsset(a: ResourceAsset, pid: string): boolean {
  const n = a.name.toLowerCase();
  if (/sha256|\.minisig$|\.sig$|\.asc$|release_notes|\.md$|\.txt$|source|源码/.test(n)) return false;
  if (/linux|darwin|macos|mac-/.test(n) || /\.tar\.gz$|\.tar\.xz$|\.deb$|\.rpm$/.test(n)) return false;
  if (pid === "lmp") return n.includes("windows") && n.endsWith(".zip");
  if (pid === "vise") return n.endsWith(".zip") && n.includes("windows");
  return /\.(zip|7z|exe)$/.test(n);
}

function assetOrder(a: ResourceAsset, pid: string): number {
  const n = a.name.toLowerCase();
  if (pid === "vise") {
    if (n.includes("runner-bundle")) return 0;
    if (n.includes("manager")) return 1;
    return 2;
  }
  if (pid === "lmp") {
    if (n.endsWith("-windows-full.zip")) return 0;
    if (n.endsWith("-windows-update.zip")) return 1;
    return 2;
  }
  if (n.endsWith(".zip")) return 0;
  if (n.endsWith(".7z")) return 1;
  return 2;
}

function assetTags(name: string, pid: string): string[] {
  const n = name.toLowerCase();
  const tags: string[] = [];
  if (pid === "vise" && n.includes("runner-bundle")) tags.push("常规推荐");
  if (n.includes("developer") || n.includes("sdk")) tags.push("开发用");
  if (n.includes("kelvaroq")) tags.push("Kelvaroq 用");
  if (n.includes("manager")) tags.push("管理器");
  if (n.includes("drop-in")) tags.push("增量/替换包");
  if (n.includes("-full.")) tags.push("完整包");
  if (n.includes("update") && !n.includes("windows-update")) tags.push("更新包");
  if (n.includes("-update.")) tags.push("增量包");
  if (n.includes("win64") || n.includes("windows-x64")) tags.push("Windows x64");
  if (pid === "lmp" && n.includes("amd")) tags.push("AMD");
  if (pid === "lmp" && n.includes("arc")) tags.push("Intel Arc");
  return Array.from(new Set(tags)).slice(0, 3);
}

export function setupResourcesPage(deps: ResourceDeps) {
  const listEl = document.getElementById("resource-list")!;
  const searchInput = document.getElementById("input-resource-search") as HTMLInputElement;
  const dirInput = document.getElementById("input-resource-dir") as HTMLInputElement;
  const summaryEl = document.getElementById("resource-summary")!;
  const states: Record<string, ResourceProviderState> = {};
  const selectedIndex: Record<string, number> = {};
  const downloading = new Set<string>();
  const downloadedPaths = new Map<string, string>();
  let filter = "all";

  for (const p of PROVIDERS) {
    states[p.id] = { status: "idle", items: [], error: "" };
    try {
      const savedDir = localStorage.getItem("bhm.resourceDownloadDir");
      if (savedDir) dirInput.value = savedDir;
    } catch {}
  }

  async function ensureDir(): Promise<string> {
    const current = dirInput.value.trim();
    if (current) {
      try { localStorage.setItem("bhm.resourceDownloadDir", current); } catch {}
      return current;
    }
    const d = await invoke<string>("resource_default_dir");
    dirInput.value = d;
    return d;
  }

  function saveDir() {
    try { localStorage.setItem("bhm.resourceDownloadDir", dirInput.value.trim()); } catch {}
  }

  function visibleAssets(rel: ResourceRelease, pid: string): ResourceAsset[] {
    return rel.assets.filter((a) => isDownloadAsset(a, pid)).sort((a, b) => assetOrder(a, pid) - assetOrder(b, pid));
  }

  function assetHtml(a: ResourceAsset, pid: string): string {
    const k = assetKey(a.url);
    const busy = downloading.has(k);
    const done = downloadedPaths.get(k);
    const tags = assetTags(a.name, pid).map((t) => `<span class="resource-asset-tag">${esc(t)}</span>`).join("");
    return `<div class="resource-asset-row">
      <div class="resource-asset-info">
        <div class="resource-asset-name" title="${esc(a.name)}">${esc(a.name)}</div>
        <div class="resource-asset-meta">${tags}<span>${esc(fmtSize(a.size))}</span></div>
      </div>
      <div class="resource-asset-actions">
        ${done ? `<span class="resource-saved-tip" title="${esc(done)}">已保存</span>` : ""}
        <button type="button" class="btn btn-pink btn-sm" data-res-act="download" data-url="${esc(a.url)}" data-file="${esc(a.name)}" ${busy ? "disabled" : ""}>${busy ? "下载中…" : "下载"}</button>
        <button type="button" class="btn btn-dark btn-sm" data-res-act="browser-dl" data-url="${esc(a.url)}" title="用系统默认浏览器打开直链下载">浏览器下载</button>
      </div>
    </div>`;
  }

  function selectedVersionHtml(rel: ResourceRelease, pid: string, idx: number, total: number): string {
    const assets = visibleAssets(rel, pid);
    const date = rel.date ? rel.date.slice(0, 10) : "";
    return `<div class="resource-selected-box">
      <div class="resource-selected-head">
        <div class="resource-selected-tags">
          <span class="resource-tag-name">${esc(rel.tag)}</span>
          ${idx === 0 ? `<span class="badge b-pink">最新</span>` : ""}
          ${rel.prerelease ? `<span class="badge b-dim">预发布</span>` : ""}
          <span class="resource-rel-date">${esc(date)}</span>
          <span class="resource-asset-count">共 ${total} 个版本可选 · 当前 ${assets.length} 个文件</span>
        </div>
        <button type="button" class="btn btn-dark btn-sm" data-res-act="open-url" data-url="${esc(rel.pageUrl)}">此版本发布页</button>
      </div>
      <div class="resource-assets">${assets.length ? assets.map((a) => assetHtml(a, pid)).join("") : `<div class="resource-empty">此版本没有筛选出 Windows 安装包资产，可点右侧「此版本发布页」查看全部文件。</div>`}</div>
    </div>`;
  }

  function versionPickerHtml(st: ResourceProviderState, pid: string): string {
    const idx = Math.min(selectedIndex[pid] || 0, Math.max(0, st.items.length - 1));
    const opts = st.items.map((r, i) => {
      const d = r.date ? r.date.slice(0, 10) : "";
      const label = `${r.tag}${r.prerelease ? "（预发布）" : ""}${d ? ` · ${d}` : ""}${i === 0 ? " · 最新" : ""}`;
      return `<option value="${i}" ${i === idx ? "selected" : ""}>${esc(label)}</option>`;
    }).join("");
    return `<div class="resource-version-row">
      <label class="resource-version-label">选择版本</label>
      <select class="input resource-version-select" data-pid="${esc(pid)}">${opts}</select>
      <span class="resource-version-count">多版本可选</span>
    </div>${st.items[idx] ? selectedVersionHtml(st.items[idx], pid, idx, st.items.length) : ""}`;
  }

  function cardHtml(p: ResourceProviderDef): string {
    const st = states[p.id];
    let body = "";
    if (st.status === "idle") {
      body = `<div class="resource-empty">尚未读取，点击右上角「刷新版本」。</div>`;
    } else if (st.status === "loading") {
      body = `<div class="resource-loading"><span class="resource-spinner"></span>正在读取官方版本列表（部分源较慢，可能需要几十秒）…</div>`;
    } else if (st.status === "error") {
      body = `<div class="resource-error">读取失败：${esc(st.error)}<div class="resource-error-actions"><button type="button" class="btn btn-pink btn-sm" data-res-act="refresh" data-pid="${esc(p.id)}">重试</button></div></div>`;
    } else if (st.items.length === 0) {
      body = `<div class="resource-empty">接口返回成功，但没有找到发布版本。可打开官方发布页查看。</div>`;
    } else {
      body = versionPickerHtml(st, p.id);
    }
    return `<section class="card resource-card" data-resource-card="${esc(p.id)}">
      <div class="resource-card-head">
        <div>
          <div class="resource-card-title-row"><h3>${esc(p.title)}</h3><span class="badge b-dim">${esc(p.badge)}</span></div>
          <p class="desc">${esc(p.desc)}</p>
          <p class="resource-note">${esc(p.note)}</p>
        </div>
        <div class="resource-card-btns">
          <button type="button" class="btn btn-dark btn-sm" data-res-act="open-url" data-url="${esc(p.pageUrl)}">官方发布页</button>
          <button type="button" class="btn btn-dark btn-sm" data-res-act="refresh" data-pid="${esc(p.id)}" ${st.status === "loading" ? "disabled" : ""}>刷新版本</button>
        </div>
      </div>
      <div class="resource-card-body">${body}</div>
    </section>`;
  }

  function renderCard(pid: string) {
    const p = PROVIDERS.find((x) => x.id === pid);
    const cur = listEl.querySelector(`[data-resource-card="${pid}"]`);
    if (!p || !cur) return;
    cur.outerHTML = cardHtml(p);
    applyFilter();
  }

  function renderAll() {
    listEl.innerHTML = PROVIDERS.map(cardHtml).join("");
    applyFilter();
  }

  function applyFilter() {
    const q = searchInput.value.trim().toLowerCase();
    for (const p of PROVIDERS) {
      const el = listEl.querySelector(`[data-resource-card="${p.id}"]`) as HTMLElement | null;
      if (!el) continue;
      const st = states[p.id];
      const extra = st.items.map((r) => `${r.tag} ${r.name} ${r.assets.map((a) => a.name).join(" ")}`).join(" ");
      const text = `${p.title} ${p.badge} ${p.desc} ${p.note} ${extra}`.toLowerCase();
      const groupOk = filter === "all" || p.group === filter;
      const qOk = !q || text.includes(q);
      el.classList.toggle("hidden", !(groupOk && qOk));
    }
  }

  function updateSummary() {
    const ok = PROVIDERS.filter((p) => states[p.id].status === "ok").length;
    const err = PROVIDERS.filter((p) => states[p.id].status === "error").length;
    const loading = PROVIDERS.filter((p) => states[p.id].status === "loading").length;
    summaryEl.textContent = `已加载 ${ok}/${PROVIDERS.length} 个项目${loading ? `，${loading} 个读取中` : ""}${err ? `，${err} 个读取失败（可重试或打开官方发布页）` : ""}。版本数据来自各项目官方发布接口。`;
  }

  async function loadProvider(pid: string, force = false) {
    const st = states[pid];
    if (!st || st.status === "loading") return;
    if (!force && (st.status === "ok" || st.status === "idle") && st.items.length > 0) return;
    st.status = "loading";
    st.error = "";
    renderCard(pid);
    updateSummary();
    try {
      const res = await invoke<{ items: ResourceRelease[]; pageUrl: string }>("resource_releases", { provider: pid, proxy: deps.proxy() });
      st.items = res.items || [];
      st.status = "ok";
      selectedIndex[pid] = Math.min(selectedIndex[pid] || 0, Math.max(0, st.items.length - 1));
      deps.log(`[获取资源] ${pid} 版本读取成功：${st.items.length} 个版本`);
    } catch (e) {
      st.status = "error";
      st.error = String(e);
      deps.log(`[获取资源] ${pid} 版本读取失败：${e}`);
    }
    renderCard(pid);
    updateSummary();
  }

  async function downloadAsset(pid: string, url: string, file: string) {
    if (downloading.has(url)) return;
    const dir = await ensureDir().catch((e) => {
      deps.status(`下载目录无效: ${e}`);
      return "";
    });
    if (!dir) return;
    downloading.add(url);
    renderCard(pid);
    deps.status(`开始下载 ${file}…`);
    deps.log(`[资源下载] 开始 ${file} -> ${dir}`);
    try {
      const r = await invoke<{ path: string; cached: boolean }>("resource_download", {
        url,
        filename: file,
        dir,
        proxy: deps.proxy(),
      });
      downloadedPaths.set(url, r.path);
      deps.status(`${r.cached ? "已有文件" : "下载完成"}：${r.path}`);
      deps.log(`[资源下载] ${r.cached ? "本地已有文件" : "完成"}：${r.path}`);
    } catch (e) {
      deps.status(`下载失败：${file}`);
      deps.log(`[资源下载失败] ${file}：${e}`);
    } finally {
      downloading.delete(url);
      renderCard(pid);
    }
  }

  listEl.addEventListener("click", (e) => {
    const el = e.target as HTMLElement;
    const btn = el.closest<HTMLElement>("[data-res-act]");
    if (!btn) return;
    const act = btn.dataset.resAct || "";
    const pid = btn.dataset.pid || "";
    const cardPid = pid || (btn.closest("[data-resource-card]") as HTMLElement | null)?.dataset.resourceCard || "";
    if (act === "refresh") void loadProvider(pid, true);
    else if (act === "open-url") {
      invoke("open_url", { url: btn.dataset.url || "" }).catch((err) => deps.status(String(err)));
    } else if (act === "download") {
      void downloadAsset(cardPid, btn.dataset.url || "", btn.dataset.file || "download.zip");
    } else if (act === "browser-dl") {
      invoke("open_url", { url: btn.dataset.url || "" }).catch((err) => deps.status(String(err)));
    }
  });

  listEl.addEventListener("change", (e) => {
    const sel = (e.target as HTMLElement).closest<HTMLSelectElement>(".resource-version-select");
    if (!sel) return;
    const pid = sel.dataset.pid || "";
    selectedIndex[pid] = Number(sel.value) || 0;
    renderCard(pid);
  });

  searchInput.addEventListener("input", applyFilter);
  document.getElementById("resource-filter-tabs")!.addEventListener("click", (e) => {
    const btn = (e.target as HTMLElement).closest<HTMLElement>(".rfilter-btn");
    if (!btn) return;
    filter = btn.dataset.rfilter || "all";
    document.querySelectorAll(".rfilter-btn").forEach((b) => b.classList.toggle("active", b === btn));
    applyFilter();
  });
  dirInput.addEventListener("change", saveDir);
  dirInput.addEventListener("blur", saveDir);
  document.getElementById("btn-resource-dir-browse")!.addEventListener("click", async () => {
    const picked = await invoke<string | null>("pick_folder");
    if (picked) {
      dirInput.value = picked;
      saveDir();
    }
  });
  document.getElementById("btn-resource-dir-open")!.addEventListener("click", async () => {
    try {
      const d = await ensureDir();
      await invoke("open_folder", { path: d });
    } catch (e) {
      deps.status(`打开下载目录失败: ${e}`);
    }
  });
  document.getElementById("btn-resource-open-proxy")!.addEventListener("click", () => deps.showNetSettings());
  document.getElementById("btn-resource-refresh-all")!.addEventListener("click", async () => {
    deps.log("[获取资源] 手动刷新全部项目版本");
    await Promise.all(PROVIDERS.map((p) => loadProvider(p.id, true)));
  });

  renderAll();
  void invoke<string>("resource_default_dir").then((d) => {
    if (!dirInput.value.trim()) dirInput.value = d;
  }).catch(() => {});

  return {
    onEnter() {
      for (const p of PROVIDERS) {
        if (states[p.id].status === "idle") void loadProvider(p.id, true);
      }
    },
  };
}
