// Zero-dependency interactive Headless Chrome CDP runner for Holt workers & Copilot.
// Reads a single JSON spec from stdin and prints a single JSON result to stdout.
import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";

const CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";

function freePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.listen(0, "127.0.0.1", () => {
      const { port } = srv.address();
      srv.close(() => resolve(port));
    });
    srv.on("error", reject);
  });
}

async function waitPort(port, timeoutMs = 4000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const ok = await new Promise((resolve) => {
      const s = net.connect({ host: "127.0.0.1", port });
      s.once("connect", () => { s.destroy(); resolve(true); });
      s.once("error", () => { s.destroy(); resolve(false); });
    });
    if (ok) return true;
    await new Promise((r) => setTimeout(r, 75));
  }
  return false;
}

class CDPClient {
  constructor(ws) {
    this.ws = ws;
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = new Map();
    ws.addEventListener("message", (ev) => {
      let msg;
      try { msg = JSON.parse(String(ev.data)); } catch { return; }
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) reject(new Error(msg.error.message || JSON.stringify(msg.error)));
        else resolve(msg.result || {});
      } else if (msg.method) {
        const fns = this.listeners.get(msg.method) || [];
        for (const fn of fns) fn(msg.params || {});
      }
    });
  }
  on(method, fn) {
    if (!this.listeners.has(method)) this.listeners.set(method, []);
    this.listeners.get(method).push(fn);
  }
  send(method, params = {}) {
    return new Promise((resolve, reject) => {
      const id = this.nextId++;
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }
  close() {
    try { this.ws.close(); } catch {}
  }
}

async function readStdin() {
  const chunks = [];
  for await (const c of process.stdin) chunks.push(c);
  return Buffer.concat(chunks).toString("utf8");
}

async function main() {
  const specArgIdx = process.argv.indexOf("--spec");
  let spec = {};
  if (specArgIdx !== -1 && process.argv[specArgIdx + 1]) {
    const specFile = path.resolve(process.argv[specArgIdx + 1]);
    spec = JSON.parse(fs.readFileSync(specFile, "utf8"));
    if (!spec.cwd) spec.cwd = process.cwd();
  } else {
    const raw = (await readStdin()).trim();
    spec = raw ? JSON.parse(raw) : {};
  }
  if (!fs.existsSync(CHROME)) {
    console.log(JSON.stringify({ ok: false, error: "Google Chrome not found at expected macOS path" }));
    return;
  }

  const cwd = spec.cwd || process.cwd();
  const viewport = String(spec.viewport || "1280,800");
  const [vw, vh] = viewport.split(",").map((n) => Number(n) || 800);
  const actions = Array.isArray(spec.actions) ? spec.actions : [];

  let appProc = null;
  let chromeProc = null;
  let cdp = null;

  const cleanup = () => {
    if (cdp) cdp.close();
    if (chromeProc) { try { chromeProc.kill("SIGKILL"); } catch {} }
    if (appProc) { try { appProc.kill("SIGKILL"); } catch {} }
  };

  try {
    let targetUrl = String(spec.url || "").trim();
    if (!targetUrl || targetUrl.startsWith("/")) {
      const appPort = await freePort();
      const startCmd = String(spec.start_command || "").trim();
      if (startCmd) {
        appProc = spawn("sh", ["-c", `PORT=${appPort} ${startCmd}`], {
          cwd,
          stdio: "ignore"
        });
      } else {
        const serverJs = [path.join(cwd, "server.js"), path.join(cwd, "src", "server.js")].find((p) =>
          fs.existsSync(p)
        );
        if (serverJs) {
          appProc = spawn("node", [serverJs], {
            cwd,
            env: { ...process.env, PORT: String(appPort), HOST: "127.0.0.1" },
            stdio: "ignore"
          });
        } else {
          const serveDir = [path.join(cwd, "dist"), path.join(cwd, "public"), cwd].find((d) =>
            fs.existsSync(path.join(d, "index.html"))
          ) || cwd;
          appProc = spawn(
            "python3",
            ["-m", "http.server", String(appPort), "--bind", "127.0.0.1", "--directory", serveDir],
            { cwd, stdio: "ignore" }
          );
        }
      }
      const ready = await waitPort(appPort, 4000);
      if (!ready) {
        console.log(JSON.stringify({ ok: false, error: `App server did not bind port ${appPort} within 4s` }));
        return;
      }
      const suffix = targetUrl.startsWith("/") ? targetUrl : "/";
      targetUrl = `http://127.0.0.1:${appPort}${suffix}`;
    }

    const cdpPort = await freePort();
    chromeProc = spawn(
      CHROME,
      [
        "--headless=new",
        "--disable-gpu",
        "--no-sandbox",
        "--hide-scrollbars",
        `--window-size=${vw},${vh}`,
        `--remote-debugging-port=${cdpPort}`,
        "about:blank"
      ],
      { stdio: "ignore" }
    );

    if (!(await waitPort(cdpPort, 5000))) {
      console.log(JSON.stringify({ ok: false, error: "Chrome DevTools port did not start" }));
      return;
    }

    let targetWs = null;
    for (let i = 0; i < 20; i++) {
      try {
        const list = await fetch(`http://127.0.0.1:${cdpPort}/json/list`).then((r) => r.json());
        const page = list.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
        if (page) {
          targetWs = page.webSocketDebuggerUrl;
          break;
        }
      } catch {}
      await new Promise((r) => setTimeout(r, 80));
    }
    if (!targetWs) {
      console.log(JSON.stringify({ ok: false, error: "No debuggable Chrome page target found" }));
      return;
    }

    const ws = new WebSocket(targetWs);
    await new Promise((resolve, reject) => {
      ws.addEventListener("open", resolve, { once: true });
      ws.addEventListener("error", reject, { once: true });
    });
    cdp = new CDPClient(ws);

    const consoleErrors = [];
    const failedRequests = [];

    cdp.on("Runtime.consoleAPICalled", (p) => {
      if (p.type === "error" || p.type === "assert") {
        const text = (p.args || []).map((a) => a.value ?? a.description ?? "").join(" ");
        consoleErrors.push(text.slice(0, 300));
      }
    });
    cdp.on("Runtime.exceptionThrown", (p) => {
      const desc = p.exceptionDetails?.exception?.description || p.exceptionDetails?.text || "Uncaught exception";
      consoleErrors.push(String(desc).slice(0, 300));
    });
    cdp.on("Network.responseReceived", (p) => {
      if (p.response && p.response.status >= 400 && !String(p.response.url || "").endsWith("/favicon.ico")) {
        failedRequests.push(`${p.response.status} ${p.response.url}`);
      }
    });
    cdp.on("Network.loadingFailed", (p) => {
      if (!p.canceled) failedRequests.push(`FAILED ${p.errorText || "network error"}`);
    });

    await cdp.send("Page.enable");
    await cdp.send("Runtime.enable");
    await cdp.send("Network.enable");
    await cdp.send("Emulation.setDeviceMetricsOverride", {
      width: vw,
      height: vh,
      deviceScaleFactor: 1,
      mobile: vw <= 480
    });

    const loaded = new Promise((resolve) => {
      cdp.on("Page.loadEventFired", resolve);
      setTimeout(resolve, 4500);
    });
    await cdp.send("Page.navigate", { url: targetUrl });
    await loaded;
    await new Promise((r) => setTimeout(r, 350));

    const evalJs = async (expression) => {
      const res = await cdp.send("Runtime.evaluate", {
        expression,
        returnByValue: true,
        awaitPromise: true
      });
      if (res.exceptionDetails) {
        throw new Error(res.exceptionDetails.exception?.description || res.exceptionDetails.text || "eval error");
      }
      return res.result?.value;
    };

    const stepResults = [];
    let lastScreenshot = null;

    for (const act of actions) {
      const type = String(act?.type || "").toLowerCase();
      try {
        if (type === "wait") {
          await new Promise((r) => setTimeout(r, Math.min(3000, Number(act.ms) || 300)));
          stepResults.push({ type, ok: true });
        } else if (type === "click") {
          const sel = JSON.stringify(String(act.selector || ""));
          const r = await evalJs(`(() => {
            const el = document.querySelector(${sel});
            if (!el) return { ok: false, error: "selector not found" };
            el.scrollIntoView({ block: "center" });
            el.click();
            return { ok: true, tag: el.tagName, text: (el.textContent || "").trim().slice(0, 80) };
          })()`);
          await new Promise((r) => setTimeout(r, 150));
          stepResults.push({ type, selector: act.selector, ...r });
        } else if (type === "type") {
          const sel = JSON.stringify(String(act.selector || ""));
          const text = JSON.stringify(String(act.text || ""));
          const clear = act.clear !== false;
          const r = await evalJs(`(() => {
            const el = document.querySelector(${sel});
            if (!el) return { ok: false, error: "selector not found" };
            el.focus();
            el.value = ${clear ? text : `el.value + ${text}`};
            el.dispatchEvent(new Event("input", { bubbles: true }));
            el.dispatchEvent(new Event("change", { bubbles: true }));
            return { ok: true, value: el.value.slice(0, 80) };
          })()`);
          await new Promise((r) => setTimeout(r, 120));
          stepResults.push({ type, selector: act.selector, ...r });
        } else if (type === "press") {
          const key = String(act.key || "Enter");
          const mods = (act.alt ? 1 : 0) | (act.ctrl ? 2 : 0) | (act.meta ? 4 : 0) | (act.shift ? 8 : 0);
          await cdp.send("Input.dispatchKeyEvent", { type: "keyDown", key, modifiers: mods });
          await cdp.send("Input.dispatchKeyEvent", { type: "keyUp", key, modifiers: mods });
          await new Promise((r) => setTimeout(r, 150));
          stepResults.push({ type, key, ok: true });
        } else if (type === "drag") {
          const x1 = Number(act.fromX) || 200;
          const y1 = Number(act.fromY) || 200;
          const x2 = Number(act.toX) || 120;
          const y2 = Number(act.toY) || 240;
          await cdp.send("Input.dispatchMouseEvent", { type: "mousePressed", x: x1, y: y1, button: "left", clickCount: 1 });
          for (let i = 1; i <= 5; i++) {
            const mx = x1 + ((x2 - x1) * i) / 5;
            const my = y1 + ((y2 - y1) * i) / 5;
            await cdp.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: mx, y: my, button: "left" });
            await new Promise((r) => setTimeout(r, 30));
          }
          await cdp.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: x2, y: y2, button: "left", clickCount: 1 });
          await new Promise((r) => setTimeout(r, 200));
          stepResults.push({ type, ok: true });
        } else if (type === "reload") {
          const reloaded = new Promise((resolve) => {
            cdp.on("Page.loadEventFired", resolve);
            setTimeout(resolve, 4000);
          });
          await cdp.send("Page.reload", { ignoreCache: false });
          await reloaded;
          await new Promise((r) => setTimeout(r, 300));
          stepResults.push({ type, ok: true });
        } else if (type === "assert_exists" || type === "assertexists") {
          const sel = JSON.stringify(String(act.selector || ""));
          const requireVisible = act.visible !== false;
          const r = await evalJs(`(() => {
            const el = document.querySelector(${sel});
            if (!el) return { ok: false, error: "selector not found" };
            const style = getComputedStyle(el);
            const visible = !el.hidden && style.display !== "none" && style.visibility !== "hidden" && Number(style.opacity) !== 0;
            if (${requireVisible} && !visible) return { ok: false, error: "element exists but is hidden" };
            return { ok: true, tag: el.tagName, visible };
          })()`);
          stepResults.push({ type, selector: act.selector, ...r });
        } else if (type === "assert_text" || type === "asserttext") {
          const sel = act.selector ? JSON.stringify(String(act.selector)) : "null";
          const expected = String(act.contains ?? act.text ?? "");
          const r = await evalJs(`(() => {
            const el = ${sel} ? document.querySelector(${sel}) : document.body;
            if (!el) return { ok: false, error: "selector not found" };
            const actual = (el.innerText || el.textContent || "").replace(/\\s+/g, " ").trim();
            const ok = actual.toLowerCase().includes(${JSON.stringify(expected.toLowerCase())});
            return ok
              ? { ok: true, matched: ${JSON.stringify(expected)} }
              : { ok: false, error: "text not found: " + ${JSON.stringify(expected)}, sample: actual.slice(0, 180) };
          })()`);
          stepResults.push({ type, selector: act.selector || "body", ...r });
        } else if (type === "assert_count" || type === "assertcount") {
          const sel = JSON.stringify(String(act.selector || ""));
          const count = Number(await evalJs(`document.querySelectorAll(${sel}).length`));
          const min = act.min !== undefined ? Number(act.min) : null;
          const max = act.max !== undefined ? Number(act.max) : null;
          const eq = act.equals !== undefined ? Number(act.equals) : null;
          let ok = true;
          let error = undefined;
          if (eq !== null && count !== eq) { ok = false; error = `expected ${eq}, got ${count}`; }
          else if (min !== null && count < min) { ok = false; error = `expected >= ${min}, got ${count}`; }
          else if (max !== null && count > max) { ok = false; error = `expected <= ${max}, got ${count}`; }
          stepResults.push(ok ? { type, selector: act.selector, ok: true, count } : { type, selector: act.selector, ok: false, count, error });
        } else if (type === "assert_no_overflow" || type === "assertnooverflow") {
          const overflow = Boolean(await evalJs(`document.documentElement.scrollWidth > window.innerWidth + 2`));
          stepResults.push(overflow ? { type, ok: false, error: "horizontal overflow detected" } : { type, ok: true });
        } else if (type === "eval") {
          const val = await evalJs(String(act.js || act.expr || "null"));
          stepResults.push({ type, ok: true, value: val });
        } else if (type === "screenshot") {
          const shotPath = act.path || path.join(cwd, ".holt-qa-shot.png");
          const { data } = await cdp.send("Page.captureScreenshot", { format: "png" });
          fs.mkdirSync(path.dirname(shotPath), { recursive: true });
          fs.writeFileSync(shotPath, Buffer.from(data, "base64"));
          lastScreenshot = shotPath;
          stepResults.push({ type, ok: true, path: shotPath });
        } else {
          stepResults.push({ type, ok: false, error: `Unknown action type: ${type}` });
        }
      } catch (err) {
        stepResults.push({ type, ok: false, error: err?.message || String(err) });
      }
    }

    const summary = await evalJs(`(() => ({
      title: document.title,
      text: (document.body?.innerText || "").replace(/\\s+/g, " ").trim().slice(0, 1200),
      overflowX: document.documentElement.scrollWidth > window.innerWidth + 2
    }))()`);

    console.log(
      JSON.stringify({
        ok: consoleErrors.length === 0 && failedRequests.length === 0 && stepResults.every((s) => s.ok !== false),
        url: targetUrl,
        title: summary?.title || "",
        overflowX: Boolean(summary?.overflowX),
        consoleErrors,
        failedRequests,
        steps: stepResults,
        domTextPreview: summary?.text || "",
        screenshotPath: lastScreenshot
      })
    );
  } catch (err) {
    console.log(JSON.stringify({ ok: false, error: err?.message || String(err) }));
  } finally {
    cleanup();
  }
}

main();
