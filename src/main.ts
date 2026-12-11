import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type Block =
  | { kind: "text"; text: string }
  | { kind: "bullet"; text: string; depth: number }
  | { kind: "code"; text: string; lang: string | null };

interface Step {
  title: string;
  line: number;
  say: Block[];
  show: Block[];
  run: { text: string; lang: string | null }[];
  expect: Block[];
  note: Block[];
  scene: string | null;
  target_secs: number | null;
}

interface Settings {
  opacity: number;
  font_size: number;
  x: number | null;
  y: number | null;
  width: number | null;
  height: number | null;
  hotkeys: Record<string, string>;
  obs: { enabled: boolean; host: string; port: number; password: string; switch_scenes: boolean; chapters: boolean };
  last_script: string | null;
}

interface SelfTest {
  outcome: "pass" | "fail" | "inconclusive" | "error";
  message: string;
  scene: string | null;
  hidden_pixels: number;
  control_pixels: number;
}

interface View {
  title: string | null;
  path: string | null;
  error: string | null;
  warnings: { line: number; message: string }[];
  index: number;
  count: number;
  step: Step | null;
  next_title: string | null;
  copied: number | null;
  click_through: boolean;
  settings_open: boolean;
  marker: boolean;
  started_at_ms: number;
  step_started_at_ms: number;
  capture: { hidden: boolean; affinity: number; os_build: number; message: string };
  settings: Settings;
  obs_status: string;
  self_test: SelfTest | null;
  self_test_running: boolean;
}

const root = document.getElementById("app")!;
let view: View | null = null;
let settingsShown = false;

// ---------- helpers ----------

const esc = (s: string) =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/** Escapes text, then renders `code` and **bold**. */
const inline = (s: string) =>
  esc(s)
    .replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");

function blocks(list: Block[]): string {
  let html = "";
  let inList = false;
  for (const b of list) {
    if (b.kind === "bullet") {
      if (!inList) html += "<ul>";
      inList = true;
      html += `<li style="margin-left:${b.depth * 1.2}em">${inline(b.text)}</li>`;
      continue;
    }
    if (inList) html += "</ul>";
    inList = false;
    html += b.kind === "code" ? `<pre>${esc(b.text)}</pre>` : `<p>${inline(b.text)}</p>`;
  }
  if (inList) html += "</ul>";
  return html;
}

const clock = (ms: number) => {
  const t = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(t / 3600);
  const m = Math.floor((t % 3600) / 60);
  const s = String(t % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
};

const keyLabel = (accel: string | undefined) =>
  (accel ?? "")
    .replace(/Arrow(Right|Left|Up|Down)/, (_, d: string) => ({ Right: "→", Left: "←", Up: "↑", Down: "↓" })[d] ?? d)
    .replace(/Key([A-Z])/, "$1")
    .replace(/\+/g, " + ");

const act = (name: string) => invoke("action", { name });

// ---------- rendering ----------

function render() {
  if (!view) return;
  const v = view;
  document.documentElement.style.setProperty("--bg-alpha", String(v.settings.opacity));
  document.documentElement.style.setProperty("--fs", `${v.settings.font_size}px`);
  document.body.classList.toggle("marker", v.marker);

  const capture = v.capture.hidden
    ? `<span class="badge ok" title="${esc(v.capture.message)}">hidden</span>`
    : `<span class="badge bad" title="${esc(v.capture.message)}">VISIBLE TO CAPTURE</span>`;
  const through = v.click_through ? `<span class="badge">click-through</span>` : "";

  const header = `
    <header data-tauri-drag-region>
      <span class="count" data-tauri-drag-region>${v.count ? `${v.index + 1}/${v.count}` : "–"}</span>
      <span class="title" data-tauri-drag-region>${v.step ? inline(v.step.title) : esc(v.title ?? "StepCue")}</span>
      ${through}${capture}
      <span class="timer" id="timer" data-tauri-drag-region></span>
    </header>`;

  const error = v.error ? `<div class="error">${esc(v.error)}</div>` : "";
  const warnings = v.warnings.length
    ? `<div class="warning">${v.warnings.map((w) => `line ${w.line}: ${esc(w.message)}`).join("<br>")}</div>`
    : "";

  let body: string;
  if (v.step) {
    const s = v.step;
    const section = (cls: string, label: string, html: string) =>
      html ? `<section class="${cls}"><h2>${label}</h2>${html}</section>` : "";
    const runs = s.run
      .map(
        (c, i) =>
          `<pre class="run${v.copied === i ? " copied" : ""}">${esc(c.text)}${
            v.copied === i ? `<span class="tag">copied</span>` : ""
          }</pre>`,
      )
      .join("");
    body =
      section("say", "Say", blocks(s.say)) +
      section("show", "Show", blocks(s.show)) +
      section("run", `Run <kbd>${esc(keyLabel(v.settings.hotkeys.copy_run))}</kbd> copies`, runs) +
      section("expect", "Expect", blocks(s.expect)) +
      section("note", "Note", blocks(s.note)) +
      (s.scene ? `<p class="scene">Scene: ${esc(s.scene)}</p>` : "");
  } else {
    const k = v.settings.hotkeys;
    body = `
      <div class="empty">
        <p>${v.path ? "This script has no steps yet: add a <code>## Step title</code> heading." : "Drop a Markdown script here, or press <kbd>" + esc(keyLabel(k.open_script)) + "</kbd> to open one."}</p>
        <table>
          <tr><td>${esc(keyLabel(k.next))} / ${esc(keyLabel(k.prev))}</td><td>next / previous step</td></tr>
          <tr><td>${esc(keyLabel(k.copy_run))}</td><td>copy the step's command</td></tr>
          <tr><td>${esc(keyLabel(k.click_through))}</td><td>click-through on / off</td></tr>
          <tr><td>${esc(keyLabel(k.toggle_visible))}</td><td>hide / show</td></tr>
          <tr><td>${esc(keyLabel(k.settings))}</td><td>settings and OBS self-test</td></tr>
        </table>
      </div>`;
  }

  const footer = v.next_title ? `<footer>Next: ${inline(v.next_title)}</footer>` : "";

  // Keep the scroll position and the settings form when re-rendering.
  const oldBody = root.querySelector(".body");
  const scrollTop = v.step && oldBody && root.dataset.step === String(v.index) ? oldBody.scrollTop : 0;
  root.dataset.step = String(v.index);
  root.querySelector("main")?.remove();
  const main = document.createElement("main");
  main.innerHTML = `${header}${error}${warnings}<div class="body">${body}</div>${footer}<div id="marker"></div>`;
  root.prepend(main);
  main.querySelector(".body")!.scrollTop = scrollTop;

  renderSettings(v);
  tick();
}

function renderSettings(v: View) {
  const existing = document.getElementById("settings");
  if (!v.settings_open) {
    existing?.remove();
    settingsShown = false;
    return;
  }
  if (!settingsShown || !existing) {
    existing?.remove();
    const panel = document.createElement("div");
    panel.id = "settings";
    const o = v.settings.obs;
    panel.innerHTML = `
      <h2>Settings</h2>
      <label>Background opacity <input type="range" id="s-opacity" min="0.2" max="1" step="0.05" value="${v.settings.opacity}"></label>
      <label>Font size <input type="number" id="s-font" min="10" max="64" value="${v.settings.font_size}"></label>
      <div class="row">
        <button data-act="open_script">Open script…</button>
        <button data-act="snap">Move to top centre</button>
      </div>
      <h2>OBS</h2>
      <p class="hint">In OBS: Tools › WebSocket Server Settings › Enable, then copy the password here.</p>
      <label>Host <input id="s-host" value="${esc(o.host)}"></label>
      <label>Port <input type="number" id="s-port" value="${o.port}"></label>
      <label>Password <input type="password" id="s-password" value="${esc(o.password)}"></label>
      <label class="check"><input type="checkbox" id="s-enabled" ${o.enabled ? "checked" : ""}> Use OBS while stepping</label>
      <label class="check"><input type="checkbox" id="s-scenes" ${o.switch_scenes ? "checked" : ""}> Switch to each step's <code>SCENE:</code></label>
      <label class="check"><input type="checkbox" id="s-chapters" ${o.chapters ? "checked" : ""}> Add chapter markers while recording</label>
      <div class="row">
        <button data-act="self_test" id="s-test">Run self-test</button>
        <button data-act="settings">Close</button>
      </div>
      <div id="s-status"></div>
      <p class="hint">Hotkeys are set in <code>settings.json</code> in StepCue's config folder.</p>`;
    root.append(panel);
    panel.addEventListener("click", (e) => {
      const name = (e.target as HTMLElement).closest("button")?.dataset.act;
      if (name) act(name);
    });
    panel.addEventListener("change", saveSettings);
    panel.querySelector("#s-opacity")!.addEventListener("input", saveSettings);
    settingsShown = true;
  }
  const t = v.self_test;
  const status = document.getElementById("s-status")!;
  status.innerHTML = `
    ${v.obs_status ? `<p class="hint">${esc(v.obs_status)}</p>` : ""}
    ${v.self_test_running ? `<p class="hint">Testing…</p>` : ""}
    ${t ? `<p class="result ${t.outcome}"><strong>${t.outcome.toUpperCase()}</strong> ${esc(t.message)}</p>` : ""}
    <p class="hint">${esc(v.capture.message)}${v.capture.os_build ? ` · Windows build ${v.capture.os_build}` : ""}</p>`;
  (document.getElementById("s-test") as HTMLButtonElement).disabled = v.self_test_running;
}

function saveSettings() {
  if (!view) return;
  const val = (id: string) => (document.getElementById(id) as HTMLInputElement);
  const settings: Settings = {
    ...view.settings,
    opacity: Number(val("s-opacity").value),
    font_size: Number(val("s-font").value) || view.settings.font_size,
    obs: {
      host: val("s-host").value.trim() || "127.0.0.1",
      port: Number(val("s-port").value) || 4455,
      password: val("s-password").value,
      enabled: val("s-enabled").checked,
      switch_scenes: val("s-scenes").checked,
      chapters: val("s-chapters").checked,
    },
  };
  invoke("update_settings", { settings }).catch((e) => {
    document.getElementById("s-status")!.insertAdjacentHTML("afterbegin", `<p class="result error">${esc(String(e))}</p>`);
  });
}

/** Updates the timers once a second without re-rendering anything else. */
function tick() {
  const el = document.getElementById("timer");
  if (!el || !view) return;
  const now = Date.now();
  const onStep = now - view.step_started_at_ms;
  const target = view.step?.target_secs;
  el.textContent = `${clock(onStep)}${target ? ` / ${clock(target * 1000)}` : ""} · ${clock(now - view.started_at_ms)}`;
  el.classList.toggle("over", !!target && onStep > target * 1000);
}

// ---------- wiring ----------

listen<View>("view", (e) => {
  view = e.payload;
  render();
});

listen<number>("scroll", (e) => {
  const body = root.querySelector(".body");
  if (body) body.scrollBy({ top: e.payload * body.clientHeight * 0.6, behavior: "smooth" });
});

setInterval(tick, 1000);

invoke<View>("get_view").then((v) => {
  view = v;
  render();
});
