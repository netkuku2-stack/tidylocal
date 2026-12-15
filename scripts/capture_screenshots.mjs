/**
 * Capture real TidyLocal UI screenshots and demo walkthrough frames by driving
 * the production build in headless Chrome/Edge over the DevTools protocol.
 *
 * Usage:
 *   npm run build && npm run preview -- --port 4173 --strictPort &
 *   node scripts/capture_screenshots.mjs
 *
 * Requires Node 22+ (global WebSocket) and a local Chrome or Edge install.
 * No npm packages are added. Set CHROME_PATH to override browser detection.
 */
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const ASSETS = path.join(ROOT, "assets");
const FRAMES = path.join(ROOT, ".demo-frames");
const APP_URL = process.env.TIDYLOCAL_URL ?? "http://localhost:4173/";
const DEBUG_PORT = 9333;

const BROWSER_CANDIDATES = [
  process.env.CHROME_PATH,
  "C:/Program Files/Google/Chrome/Application/chrome.exe",
  "C:/Program Files (x86)/Google/Chrome/Application/chrome.exe",
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
  "/usr/bin/chromium-browser",
].filter(Boolean);

function findBrowser() {
  const found = BROWSER_CANDIDATES.find((candidate) => fs.existsSync(candidate));
  if (!found) throw new Error("No Chrome/Edge browser found. Set CHROME_PATH.");
  return found;
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

class CDP {
  constructor(ws) {
    this.ws = ws;
    this.nextId = 0;
    this.pending = new Map();
    ws.addEventListener("message", (event) => {
      const message = JSON.parse(event.data);
      if (message.id && this.pending.has(message.id)) {
        const { resolve, reject } = this.pending.get(message.id);
        this.pending.delete(message.id);
        if (message.error) reject(new Error(message.error.message));
        else resolve(message.result);
      }
    });
  }

  send(method, params = {}) {
    const id = ++this.nextId;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }
}

async function connect(port, profileDir) {
  const browser = findBrowser();
  const child = spawn(
    browser,
    [
      "--headless=new",
      "--disable-gpu",
      "--hide-scrollbars",
      "--no-first-run",
      "--no-default-browser-check",
      "--disable-extensions",
      "--disable-background-networking",
      `--remote-debugging-port=${port}`,
      `--user-data-dir=${profileDir}`,
      "--window-size=1440,980",
      "about:blank",
    ],
    { stdio: "ignore" },
  );

  let version = null;
  for (let attempt = 0; attempt < 60; attempt += 1) {
    try {
      const response = await fetch(`http://127.0.0.1:${port}/json/version`);
      if (response.ok) {
        version = await response.json();
        break;
      }
    } catch {
      // browser still starting
    }
    await sleep(200);
  }
  if (!version) {
    child.kill();
    throw new Error("Browser did not expose the DevTools endpoint in time.");
  }

  let target = null;
  for (let attempt = 0; attempt < 20; attempt += 1) {
    const response = await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: "PUT" });
    if (response.ok) {
      target = await response.json();
      break;
    }
    await sleep(200);
  }
  if (!target?.webSocketDebuggerUrl) {
    child.kill();
    throw new Error("Could not create a DevTools page target.");
  }

  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve, { once: true });
    ws.addEventListener("error", () => reject(new Error("DevTools WebSocket failed")), { once: true });
  });

  return { child, cdp: new CDP(ws), ws };
}

async function main() {
  fs.mkdirSync(ASSETS, { recursive: true });
  fs.mkdirSync(FRAMES, { recursive: true });
  for (const entry of fs.readdirSync(FRAMES)) fs.rmSync(path.join(FRAMES, entry), { force: true });

  const profileDir = fs.mkdtempSync(path.join(os.tmpdir(), "tidylocal-shots-"));
  const { child, cdp, ws } = await connect(DEBUG_PORT, profileDir);

  const evaluate = async (expression) => {
    const result = await cdp.send("Runtime.evaluate", {
      expression,
      returnByValue: true,
      awaitPromise: true,
    });
    if (result.exceptionDetails) {
      throw new Error(
        `Page evaluation failed: ${
          result.exceptionDetails.exception?.description ?? result.exceptionDetails.text
        }`,
      );
    }
    return result.result?.value;
  };

  const waitFor = async (expression, label, timeout = 15000) => {
    const started = Date.now();
    while (Date.now() - started < timeout) {
      if (await evaluate(`Boolean(${expression})`)) return;
      await sleep(120);
    }
    throw new Error(`Timed out waiting for ${label}`);
  };

  const clickText = async (text, selector = 'button, [role="button"], a') => {
    const clicked = await evaluate(`(() => {
      const nodes = [...document.querySelectorAll(${JSON.stringify(selector)})];
      const wanted = ${JSON.stringify(text)};
      const element = nodes.find((node) => {
        const style = getComputedStyle(node);
        const visible = node.offsetParent !== null && style.visibility !== "hidden";
        return visible && node.textContent.replace(/\\s+/g, " ").trim().includes(wanted);
      });
      if (!element) return false;
      element.click();
      return true;
    })()`);
    if (!clicked) throw new Error(`Clickable element not found: ${text}`);
  };

  const setViewport = (width, height, scale) =>
    cdp.send("Emulation.setDeviceMetricsOverride", {
      width,
      height,
      deviceScaleFactor: scale,
      mobile: false,
    });

  const screenshot = async (file, format = "png") => {
    const params = { format, fromSurface: true };
    if (format === "jpeg") params.quality = 86;
    const { data } = await cdp.send("Page.captureScreenshot", params);
    fs.writeFileSync(file, Buffer.from(data, "base64"));
    const kb = (fs.statSync(file).size / 1024).toFixed(0);
    console.log(`  captured ${path.basename(file)} (${kb} KB)`);
  };

  const reload = async () => {
    await cdp.send("Page.reload", { ignoreCache: true });
    await waitFor(`document.readyState === "complete" && document.fonts.status === "loaded"`, "reload");
    await sleep(500);
  };

  try {
    await cdp.send("Page.enable");
    await cdp.send("Runtime.enable");

    // ---------------------------------------------------------------- shots
    console.log("Pass 1: high-resolution screenshots (1440x980 @2x)");
    await setViewport(1440, 980, 2);
    await cdp.send("Page.navigate", { url: APP_URL });
    await waitFor(`document.readyState === "complete"`, "initial load");
    await waitFor(`document.querySelector('[aria-label="Welcome to TidyLocal"]')`, "onboarding modal");
    await evaluate(`document.fonts.ready.then(() => true)`);
    await sleep(700);
    await screenshot(path.join(ASSETS, "screenshot-onboarding.png"));

    await clickText("Continue");
    await waitFor(`document.body.innerText.includes("Test-scan Downloads")`, "onboarding step 2");
    await sleep(900);

    await clickText("Test-scan Downloads");
    await waitFor(
      `document.body.innerText.includes("invoice-final-FINAL-v3.pdf") && document.querySelectorAll('input[type="checkbox"]').length > 0`,
      "mock scan results",
    );
    await sleep(600);
    await screenshot(path.join(ASSETS, "screenshot-organize.png"));

    // Let the scan toast auto-dismiss so secondary pages capture clean.
    await sleep(4800);

    await clickText("Folder Tree View");
    await sleep(650);
    await screenshot(path.join(ASSETS, "screenshot-tree.png"));

    await clickText("Watch Mode", 'nav button, aside button, button');
    await sleep(700);
    await screenshot(path.join(ASSETS, "screenshot-watch.png"));

    await clickText("History & Undo", 'nav button, aside button, button');
    await sleep(700);
    await screenshot(path.join(ASSETS, "screenshot-history.png"));

    await clickText("Settings", 'nav button, aside button, button');
    await sleep(700);
    await screenshot(path.join(ASSETS, "screenshot-settings.png"));

    await evaluate(`document.getElementById("about-tidylocal")?.scrollIntoView({ block: "end" })`);
    await sleep(700);
    await screenshot(path.join(ASSETS, "screenshot-about.png"));

    await evaluate(`document.getElementById("about-tidylocal")?.scrollIntoView({ block: "start" })`);
    await clickText("Organize", 'nav button, aside button, button');
    await sleep(600);
    await evaluate(
      `document.dispatchEvent(new KeyboardEvent("keydown", { key: "k", ctrlKey: true, bubbles: true, cancelable: true }))`,
    );
    await sleep(650);
    await screenshot(path.join(ASSETS, "screenshot-command-palette.png"));

    // ------------------------------------------------------------------ gif
    console.log("Pass 2: walkthrough frames (1280x800 @1x)");
    await setViewport(1280, 800, 1);
    await evaluate(`window.localStorage.removeItem("tidylocal.onboarded")`);
    await reload();
    await waitFor(`document.querySelector('[aria-label="Welcome to TidyLocal"]')`, "onboarding modal (gif)");
    await sleep(650);
    await screenshot(path.join(FRAMES, "01-onboarding.jpg"), "jpeg");

    await clickText("Continue");
    await waitFor(`document.body.innerText.includes("Test-scan Downloads")`, "step 2 (gif)");
    await sleep(900);
    await screenshot(path.join(FRAMES, "02-health-check.jpg"), "jpeg");

    await clickText("Test-scan Downloads");
    await waitFor(`document.body.innerText.includes("invoice-final-FINAL-v3.pdf")`, "table (gif)");
    await sleep(700);
    await screenshot(path.join(FRAMES, "03-organize-table.jpg"), "jpeg");

    await clickText("Folder Tree View");
    await sleep(650);
    await screenshot(path.join(FRAMES, "04-folder-tree.jpg"), "jpeg");

    await clickText("Watch Mode", 'nav button, aside button, button');
    await sleep(700);
    await screenshot(path.join(FRAMES, "05-watch-mode.jpg"), "jpeg");

    await clickText("History & Undo", 'nav button, aside button, button');
    await sleep(700);
    await screenshot(path.join(FRAMES, "06-history.jpg"), "jpeg");

    console.log("Done.");
  } finally {
    try {
      ws.close();
    } catch {
      // ignore
    }
    child.kill();
    await sleep(400);
    try {
      fs.rmSync(profileDir, { recursive: true, force: true });
    } catch {
      // profile may still be locked on Windows; retry next run
    }
  }
}

main().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
