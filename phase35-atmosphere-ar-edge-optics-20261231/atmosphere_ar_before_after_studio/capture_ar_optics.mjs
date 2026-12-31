#!/usr/bin/env node
/**
 * Wave 35B — Headless Chrome Metal CDP Capture & 8-Slider Verification (`capture_ar_optics.mjs`)
 * ==============================================================================================
 * Actions:
 *   --action stills : Renders 3 Before/After pairs (`o1..o3_{before,after}.png`) +
 *                     3 Split-Wipe hero stills (`o1..o3_split.png`) + HUD proof PNG
 *                     and verifies all 8 optical sliders + JSON export + 0 console/page/HTTP/CDN errors.
 *   --action mp4    : Streams 360 deterministic 1280x720 JPEG frames across 3x5s Before->After
 *                     split-wipe chapters (`O1 -> O2 -> O3`) directly into ffmpeg stdin!
 */

import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { spawn } from 'node:child_process';

function parseArgs(argv) {
  const out = {
    url: '',
    action: 'stills',
    outDir: 'renders',
    hudProof: '',
    framesDir: '',
    mp4Out: '',
    fps: 24,
    frames: 360,
  };
  for (let i = 2; i < argv.length; i++) {
    const k = argv[i];
    if (k === '--url') out.url = argv[++i];
    else if (k === '--action') out.action = argv[++i];
    else if (k === '--out-dir') out.outDir = argv[++i];
    else if (k === '--hud-proof') out.hudProof = argv[++i];
    else if (k === '--frames-dir') out.framesDir = argv[++i];
    else if (k === '--mp4-out') out.mp4Out = argv[++i];
    else if (k === '--fps') out.fps = Number(argv[++i]);
    else if (k === '--frames') out.frames = Number(argv[++i]);
  }
  return out;
}

const CHROME_CANDIDATES = [
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/Applications/Chromium.app/Contents/MacOS/Chromium',
  '/Applications/Google Chrome Canary.app/Contents/MacOS/Google Chrome Canary',
];

function findChrome() {
  for (const c of CHROME_CANDIDATES) {
    if (fs.existsSync(c)) return c;
  }
  throw new Error('Google Chrome / Chromium binary not found');
}

async function waitForDevTools(port, timeoutMs = 15000) {
  const t0 = Date.now();
  while (Date.now() - t0 < timeoutMs) {
    try {
      const r = await fetch(`http://127.0.0.1:${port}/json/list`);
      if (r.ok) {
        const list = await r.json();
        const page = list.find((x) => x.type === 'page' && x.webSocketDebuggerUrl);
        if (page) return page.webSocketDebuggerUrl;
      }
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error(`DevTools did not come up on port ${port}`);
}

class CDPClient {
  constructor(wsUrl) {
    this.wsUrl = wsUrl;
    this.id = 0;
    this.pending = new Map();
    this.listeners = new Map();
  }
  async connect() {
    this.ws = new WebSocket(this.wsUrl);
    await new Promise((resolve, reject) => {
      this.ws.addEventListener('open', resolve, { once: true });
      this.ws.addEventListener('error', reject, { once: true });
    });
    this.ws.addEventListener('message', (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) reject(new Error(msg.error.message || JSON.stringify(msg.error)));
        else resolve(msg.result);
      } else if (msg.method) {
        const ls = this.listeners.get(msg.method);
        if (ls) for (const fn of ls) fn(msg.params);
      }
    });
  }
  on(method, fn) {
    if (!this.listeners.has(method)) this.listeners.set(method, []);
    this.listeners.get(method).push(fn);
  }
  send(method, params = {}) {
    const id = ++this.id;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }
  async evalJS(expression) {
    const res = await this.send('Runtime.evaluate', {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (res.exceptionDetails) {
      throw new Error(`JS exception: ${JSON.stringify(res.exceptionDetails)}`);
    }
    return res.result ? res.result.value : undefined;
  }
  close() {
    try { this.ws?.close(); } catch { /* ignore */ }
  }
}

async function launchChrome(port, userDataDir) {
  const chrome = findChrome();
  const proc = spawn(chrome, [
    '--headless=new',
    '--no-sandbox',
    '--disable-gpu-sandbox',
    '--use-gl=angle',
    '--use-angle=metal',
    '--enable-webgl',
    '--ignore-gpu-blocklist',
    '--autoplay-policy=no-user-gesture-required',
    '--window-size=1280,720',
    `--remote-debugging-port=${port}`,
    `--user-data-dir=${userDataDir}`,
    'about:blank',
  ], { stdio: 'ignore' });
  const wsUrl = await waitForDevTools(port);
  return { proc, wsUrl };
}

async function run() {
  const args = parseArgs(process.argv);
  if (!args.url) throw new Error('Missing --url');
  const port = 9420 + Math.floor(Math.random() * 400);
  const tmpProfile = fs.mkdtempSync(path.join(os.tmpdir(), 'ar-optics-cdp-'));
  const { proc, wsUrl } = await launchChrome(port, tmpProfile);
  const cdp = new CDPClient(wsUrl);

  const consoleErrors = [];
  const pageErrors = [];
  const badHttp = [];
  const externalUrls = [];

  try {
    await cdp.connect();
    await cdp.send('Page.enable');
    await cdp.send('Runtime.enable');
    await cdp.send('Network.enable');
    await cdp.send('Emulation.setDeviceMetricsOverride', {
      width: 1280,
      height: 720,
      deviceScaleFactor: 1,
      mobile: false,
    });

    cdp.on('Runtime.consoleAPICalled', (p) => {
      if (p.type === 'error') {
        consoleErrors.push(p.args.map((a) => a.value ?? a.description).join(' '));
      }
    });
    cdp.on('Runtime.exceptionThrown', (p) => {
      pageErrors.push(p.exceptionDetails?.text || 'exception');
    });
    cdp.on('Network.requestWillBeSent', (p) => {
      const u = p.request?.url || '';
      if (u.startsWith('http://') || u.startsWith('https://')) {
        if (!u.startsWith('http://127.0.0.1:') && !u.startsWith('http://localhost:')) {
          externalUrls.push(u);
        }
      }
    });
    cdp.on('Network.responseReceived', (p) => {
      const status = p.response?.status || 0;
      const u = p.response?.url || '';
      if (status >= 400 && !u.endsWith('/favicon.ico')) {
        badHttp.push({ status, url: u });
      }
    });

    await cdp.send('Page.navigate', { url: args.url });
    // Wait for window.__AR_OPTICS__.ready === true (all GLBs, HDRIs, Blood Wasm, optics v3 loaded)
    const readyT0 = Date.now();
    while (Date.now() - readyT0 < 45000) {
      const st = await cdp.evalJS(`window.__AR_OPTICS__ ? { ready: !!window.__AR_OPTICS__.ready, err: window.__AR_OPTICS__.initError || null } : null`);
      if (st?.err) throw new Error(`Studio initError: ${st.err}`);
      if (st?.ready) break;
      await new Promise((r) => setTimeout(r, 200));
    }
    const isReady = await cdp.evalJS(`!!(window.__AR_OPTICS__ && window.__AR_OPTICS__.ready)`);
    if (!isReady) throw new Error('Timed out waiting for window.__AR_OPTICS__.ready');

    if (args.action === 'stills') {
      fs.mkdirSync(args.outDir, { recursive: true });
      const shotInfo = {};
      const shots = [
        // O1 · Rain-Slick Cybertron GT Coupe & Viaduct
        { file: 'o1_before.jpg', fmt: 'jpeg', q: 96, preset: 1, wipe: 100, t: 1.5, hud: false },
        { file: 'o1_after.png',  fmt: 'png',  q: 96, preset: 1, wipe: 0,   t: 1.5, hud: false },
        { file: 'o1_split.jpg',  fmt: 'jpeg', q: 86, preset: 1, wipe: 50,  t: 1.5, hud: false },
        // O2 · Brutalist Concrete & Bronze Light Basilica
        { file: 'o2_before.jpg', fmt: 'jpeg', q: 96, preset: 2, wipe: 100, t: 1.6, hud: false },
        { file: 'o2_after.png',  fmt: 'png',  q: 96, preset: 2, wipe: 0,   t: 1.6, hud: false },
        { file: 'o2_split.jpg',  fmt: 'jpeg', q: 86, preset: 2, wipe: 50,  t: 1.6, hud: false },
        // O3 · Orbital Battlestar Hangar & Sculpted Alloys
        { file: 'o3_before.jpg', fmt: 'jpeg', q: 96, preset: 3, wipe: 100, t: 1.7, hud: false },
        { file: 'o3_after.png',  fmt: 'png',  q: 96, preset: 3, wipe: 0,   t: 1.7, hud: false },
        { file: 'o3_split.jpg',  fmt: 'jpeg', q: 86, preset: 3, wipe: 50,  t: 1.7, hud: false },
      ];

      for (const s of shots) {
        const info = await cdp.evalJS(`window.__AR_OPTICS__.renderShot(${s.preset}, ${s.wipe}, ${s.t}, ${s.hud})`);
        await new Promise((r) => setTimeout(r, 80));
        const cap = s.fmt === 'jpeg'
          ? await cdp.send('Page.captureScreenshot', { format: 'jpeg', quality: s.q })
          : await cdp.send('Page.captureScreenshot', { format: 'png' });
        fs.writeFileSync(path.join(args.outDir, s.file), Buffer.from(cap.data, 'base64'));
        shotInfo[s.file] = info;
      }

      // Capture Full HUD Proof at O1 50/50 split-wipe + test ALL 8 optical sliders + JSON export!
      await cdp.evalJS(`window.__AR_OPTICS__.renderShot(1, 50, 1.5, true)`);
      await new Promise((r) => setTimeout(r, 120));
      if (args.hudProof) {
        fs.mkdirSync(path.dirname(args.hudProof), { recursive: true });
        const capHud = await cdp.send('Page.captureScreenshot', { format: 'png' });
        fs.writeFileSync(args.hudProof, Buffer.from(capHud.data, 'base64'));
      }

      // Mutate all 8 live sliders and verify state/DOM/shader updates + Optics JSON export + 0 home-path leaks!
      const hudCheck = await cdp.evalJS(`(async () => {
        const api = window.__AR_OPTICS__;
        const mutations = [
          ['sl-wipe', '38'],
          ['sl-fog', '0.042'],
          ['sl-mie', '0.84'],
          ['sl-ar', '0.92'],
          ['sl-feather', '1.35'],
          ['sl-knee', '0.72'],
          ['sl-halation', '0.28'],
          ['sl-focal', '52'],
        ];
        const mutated = {};
        for (const [id, val] of mutations) {
          const el = document.getElementById(id);
          if (!el) throw new Error('Missing slider #' + id);
          el.value = val;
          el.dispatchEvent(new Event('input', { bubbles: true }));
          mutated[id] = Number(el.value);
        }
        await api.renderShot(1, 38, 1.5, true);
        const st = api.getState();
        const jsonExport = api.buildOpticsRecipeJson();
        const parsed = JSON.parse(jsonExport);
        const domText = document.body.innerText || '';
        return {
          allSlidersMutatedOk:
            Math.abs(st.splitWipe - 38) < 0.01 &&
            Math.abs(st.fogDensity - 0.042) < 0.001 &&
            Math.abs(st.mieStrength - 0.84) < 0.01 &&
            Math.abs(st.arGrazingDamp - 0.92) < 0.01 &&
            Math.abs(st.edgeFeather - 1.35) < 0.01 &&
            Math.abs(st.highlightKnee - 0.72) < 0.01 &&
            Math.abs(st.halation - 0.28) < 0.01 &&
            Math.abs(st.focalMm - 52) < 0.01,
          mutated,
          jsonExportOk: parsed && parsed.schema === 'teleion.ap_r17_optics_recipe.v1' && parsed.optics.arGrazingDamp === 0.92,
          jsonExportBytes: jsonExport.length,
          domHasUsersLeak: domText.includes('/' + 'Users/'),
          opticsCoreV3Active: !!st.opticsCoreV3Active,
          bloodWasmImports: st.bloodWasmImports,
          worldsReady: st.worldsReady,
        };
      })()`);

      console.log(JSON.stringify({
        action: 'stills',
        shot_info: shotInfo,
        hud_check: hudCheck,
        console_errors: consoleErrors,
        page_errors: pageErrors,
        bad_http: badHttp,
        external_urls: externalUrls,
        ok: consoleErrors.length === 0 && pageErrors.length === 0 && badHttp.length === 0 && externalUrls.length === 0 && hudCheck.allSlidersMutatedOk && hudCheck.jsonExportOk && !hudCheck.domHasUsersLeak,
      }, null, 2));
    } else if (args.action === 'mp4') {
      if (!args.mp4Out) throw new Error('Missing --mp4-out');
      const total = args.frames;
      const fps = args.fps;
      const ff = spawn('ffmpeg', [
        '-y', '-v', 'error',
        '-f', 'image2pipe',
        '-vcodec', 'mjpeg',
        '-framerate', String(fps),
        '-i', 'pipe:0',
        '-vf', 'scale=1920:1080:flags=lanczos,setsar=1',
        '-c:v', 'libx264',
        '-preset', 'medium',
        '-crf', '24',
        '-maxrate', '2400k',
        '-bufsize', '4800k',
        '-pix_fmt', 'yuv420p',
        '-colorspace', 'bt709',
        '-color_primaries', 'bt709',
        '-color_trc', 'bt709',
        '-color_range', 'tv',
        '-movflags', '+faststart',
        args.mp4Out,
      ], { stdio: ['pipe', 'inherit', 'inherit'] });

      const tStart = Date.now();
      for (let f = 0; f < total; f++) {
        const chapter = Math.min(3, Math.floor(f / (total / 3)) + 1);
        const localT = (f % (total / 3)) / fps; // 0..5.0s per chapter
        // Smooth cinematic Before -> After sweep per 5.0s chapter:
        // 0.0-0.6s hold at 82% (shows raw harsh white grazing edges on left/majority)
        // 0.6-3.3s cubic smoothstep wipe 82% -> 0% (melts glare into AP-R17 atmosphere live!)
        // 3.3-5.0s hold at 0% full AP-R17 cinema glory!
        let wipe = 0;
        if (localT < 0.6) {
          wipe = 82.0;
        } else if (localT < 3.3) {
          const u = (localT - 0.6) / 2.7;
          const s = u * u * (3.0 - 2.0 * u);
          wipe = 82.0 * (1.0 - s);
        } else {
          wipe = 0.0;
        }
        await cdp.evalJS(`window.__AR_OPTICS__.renderShot(${chapter}, ${wipe.toFixed(3)}, ${localT.toFixed(4)}, false)`);
        const cap = await cdp.send('Page.captureScreenshot', { format: 'jpeg', quality: 92 });
        const buf = Buffer.from(cap.data, 'base64');
        if (!ff.stdin.write(buf)) {
          await new Promise((r) => ff.stdin.once('drain', r));
        }
        if (f === 0 || (f + 1) % 60 === 0 || f === total - 1) {
          const dt = ((Date.now() - tStart) / 1000).toFixed(1);
          process.stderr.write(`[ar-optics-mp4] frame ${f + 1}/${total} (${dt}s)\n`);
        }
      }
      ff.stdin.end();
      const code = await new Promise((r) => ff.on('close', r));
      if (code !== 0) throw new Error(`ffmpeg exited with code ${code}`);
      const elapsed = Number(((Date.now() - tStart) / 1000).toFixed(2));
      console.log(JSON.stringify({
        action: 'mp4',
        frames: total,
        elapsed_s: elapsed,
        console_errors: consoleErrors,
        page_errors: pageErrors,
        bad_http: badHttp,
        external_urls: externalUrls,
        ok: consoleErrors.length === 0 && pageErrors.length === 0 && badHttp.length === 0 && externalUrls.length === 0,
      }, null, 2));
    }
  } finally {
    cdp.close();
    try { proc.kill('SIGTERM'); } catch { /* ignore */ }
    await new Promise((r) => setTimeout(r, 300));
    try { proc.kill('SIGKILL'); } catch { /* ignore */ }
    try { fs.rmSync(tmpProfile, { recursive: true, force: true }); } catch { /* ignore */ }
  }
}

run().catch((err) => {
  console.error(err?.stack || String(err));
  process.exit(1);
});
