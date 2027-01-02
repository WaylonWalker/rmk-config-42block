// Exercise the real WASM page in Chromium without an HTTP server or keyboard.
import { spawn } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
const [url, out, mode] = process.argv.slice(2);
if (!url || !out || (mode && mode !== '--startup-only')) throw new Error('Usage: node smoke.mjs FILE_URL SCREENSHOT_PREFIX [--startup-only]');
const startupOnly = mode === '--startup-only';
const profile = await mkdtemp(join(tmpdir(), 'tmk-browser-'));
const chrome = spawn(process.env.TMK_CHROMIUM || 'chromium', ['--headless', '--no-sandbox', '--use-gl=angle',
  '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--allow-file-access-from-files',
  '--remote-debugging-pipe', '--user-data-dir=' + profile, 'about:blank'],
  { stdio: ['ignore', 'ignore', 'pipe', 'pipe', 'pipe'] });
const chromeClosed = new Promise(resolve => chrome.once('close', resolve));
let serial = 0, data = '', sessionId;
const requests = new Map(), errors = [];
let stopped, stderr = '';
chrome.stderr.setEncoding('utf8');
chrome.stderr.on('data', chunk => { stderr = (stderr + chunk).slice(-8192); });
function failure(reason) {
  return new Error(reason + (stderr ? '\nChromium stderr (tail):\n' + stderr : ''));
}
function failPending(reason) {
  stopped = reason;
  for (const pending of requests.values()) pending.reject(failure(reason));
}
chrome.once('error', error => failPending('Chromium launch failed: ' + error.message));
chrome.once('exit', (code, signal) => failPending('Chromium exited: ' + (signal || code)));
chrome.stdio[3].on('error', error => failPending('Chromium CDP write pipe: ' + error.message));
chrome.stdio[4].on('error', error => failPending('Chromium CDP read pipe: ' + error.message));
chrome.stdio[4].on('data', (chunk) => {
  data += chunk;
  let delimiter;
  while ((delimiter = data.indexOf('\0')) >= 0) {
    const message = JSON.parse(data.slice(0, delimiter));
    data = data.slice(delimiter + 1);
    if (message.method === 'Runtime.exceptionThrown') errors.push(message.params.exceptionDetails.text);
    requests.get(message.id)?.resolve(message);
  }
});
async function send(method, params = {}, browser = false, timeout = 4500) {
  if (stopped) throw failure(stopped);
  const id = ++serial;
  const response = await new Promise((resolve, reject) => {
    const done = callback => value => { clearTimeout(deadline); requests.delete(id); callback(value); };
    const deadline = setTimeout(() => done(reject)(failure(method + ' timed out')), timeout);
    requests.set(id, { resolve: done(resolve), reject: done(reject) });
    chrome.stdio[3].write(JSON.stringify({ id, method, params, ...(!browser && sessionId ? { sessionId } : {}) }) + '\0');
  });
  if (response.error) throw new Error(JSON.stringify(response.error));
  return response.result;
}
async function click(x, y) {
  for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) {
    await send('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', clickCount: 1 });
  }
}
async function tap(x, y) {
  await send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
  await send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
}
async function key(key, code, virtual) {
  for (const type of ['keyDown', 'keyUp']) {
    await send('Input.dispatchKeyEvent', { type, key, code, windowsVirtualKeyCode: virtual });
  }
}
async function png() {
  return (await send('Page.captureScreenshot', { format: 'png' })).data;
}
async function evaluate(expression) {
  const response = await send('Runtime.evaluate', { expression, returnByValue: true });
  if (response.exceptionDetails) throw new Error(response.exceptionDetails.text);
  return response.result.value;
}
async function until(expression, message) {
  const until = Date.now() + 7500;
  while (Date.now() < until) {
    if (await evaluate(expression)) return;
    await wait(125);
  }
  throw new Error(message);
}

function fakeHid() {
  const trace = { requests: [], chosen: 0, closed: 0, wrongIdentity: false, protocolMinor: 4, oldConnection: false };
  window.fixtureTrace = trace;

  function readCobs(encoded) {
    const bytes = [];
    for (let i = 0; i < encoded.length;) {
      const block = encoded[i++];
      for (let j = 1; j < block; j++) bytes.push(encoded[i++]);
      if (block !== 255 && i < encoded.length) bytes.push(0);
    }
    return bytes;
  }
  function makeCobs(raw) {
    const bytes = [0];
    let at = 0;
    for (const value of raw) {
      if (value === 0) {
        bytes[at] = bytes.length - at;
        at = bytes.length;
        bytes.push(0);
      } else bytes.push(value);
    }
    bytes[at] = bytes.length - at;
    return bytes.concat(0);
  }
  function vint(value) {
    const bytes = [];
    for (; value >= 128; value >>= 7) bytes.push(128 | (value & 127));
    return bytes.concat(value);
  }
  function string(value) { return [value.length, ...Array.from(value, c => c.charCodeAt(0))]; }

  const hid = new EventTarget();
  class Device extends EventTarget {
    opened = false;
    productName = 'TMK fixture_2';
    vendorId = 0x4c4b;
    productId = 0x4643;
    collections = [{ usagePage: 0xff14, usage: 0x61 }];
    async open() { this.opened = true; }
    async close() { this.opened = false; trace.closed++; }
    async sendReport(reportId, bytes) {
      const end = bytes.indexOf(0);
      const request = readCobs(bytes.slice(0, end));
      if (!this.opened || reportId !== 0 || bytes.length !== 32 || request.length !== 3)
        throw new Error('Unexpected HID request framing');
      const command = request[0] | (request[1] << 8);
      trace.requests.push(command);
      const info = [0, 0, 8, 0, ...vint(this.vendorId), ...vint(this.productId),
        ...string('TMK'), ...string(trace.wrongIdentity ? 'different' : 'TMK fixture'),
        ...string('rynk:ci-fixture')];
      const replies = {
        1: [0, 0, trace.protocolMinor],
        10: info,
        0x801: [0, 3],
        0x803: [0, 1, 1, 1, 87],
        0x702: trace.oldConnection ? [0, 3, 1, 1, 1, 0, 1] : [0, 3, 1, 1, 1, 1, 0, 1],
        0x806: [0, 1],
      };
      if (!replies[command]) throw new Error('Outside the read-only allowlist');
      const response = makeCobs([...request, ...replies[command]]);
      for (let i = 0; i < response.length; i += 32) {
        const data = new Uint8Array(32);
        data.set(response.slice(i, i + 32));
        const event = new Event('inputreport');
        Object.defineProperties(event, { data: { value: new DataView(data.buffer) }, reportId: { value: 0 } });
        this.dispatchEvent(event);
      }
    }
  }
  const device = new Device();
  hid.requestDevice = async ({ filters }) => {
    if (!navigator.userActivation.isActive || filters.length !== 1 ||
        filters[0].usagePage !== 0xff14 || filters[0].usage !== 0x61)
      throw new Error('Chooser must be driven by a real click on the pinned collection');
    trace.chosen++;
    return [device];
  };
  window.fixtureDisconnect = () => {
    device.opened = false;
    const event = new Event('disconnect');
    Object.defineProperty(event, 'device', { value: device });
    hid.dispatchEvent(event);
  };
  Object.defineProperty(navigator, 'hid', { configurable: true, value: hid });
}

async function clickConnect() {
  const center = await evaluate("(() => {const r = document.getElementById('tmk-live-connect').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2];})()");
  await click(...center);
}

try {
  // Single protocol readiness handshake. Only the cold startup has a longer
  // deadline; subsequent CDP commands retain their normal per-command limit.
  const version = await send('Browser.getVersion', {}, true, 25000);
  if (!version.product || !version.protocolVersion) throw failure('Chromium returned invalid CDP readiness');
  const startupDeadline = Date.now() + 5000;
  let target;
  do {
    const { targetInfos } = await send('Target.getTargets', {}, true, Math.min(4500, Math.max(1, startupDeadline - Date.now())));
    target = targetInfos.find(t => t.type === 'page');
    if (!target && Date.now() < startupDeadline) await wait(50);
  } while (!target && Date.now() < startupDeadline);
  if (!target) throw failure('Chromium did not create an initial page target');
  ({ sessionId } = await send('Target.attachToTarget', { targetId: target.targetId, flatten: true }, true));
  await send('Runtime.enable');
  await send('Page.enable');
  if (startupOnly) {
    if (await evaluate('document.location.href') !== 'about:blank') throw failure('Unexpected startup page');
    console.log('Chromium CDP ready; initial page attached and evaluated');
  } else {
  await send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 900, deviceScaleFactor: 1, mobile: false });
  const fixtureMode = await send('Page.addScriptToEvaluateOnNewDocument', { source: "(" + fakeHid.toString() + ")()" });
  await send('Page.navigate', { url });
  await until('document.getElementById("boot")?.hidden === true', 'WASM canvas did not finish booting');

  if (await evaluate('fixtureTrace.requests.length !== 0')) throw new Error('Unprompted device read');
  await clickConnect();
  await until('fixtureTrace.requests.includes(0x806) && document.getElementById("tmk-live-connect").textContent === "Disconnect"', 'Live status never arrived');
  const reads = await evaluate('fixtureTrace.requests.slice(0, 7)');
  if (reads.join() !== '1,10,10,2049,2051,1794,2054') throw new Error('Unexpected read sequence: ' + reads);
  await wait(250);
  await writeFile(out + '-live.png', Buffer.from(await png(), 'base64'));

  await clickConnect();
  await until('fixtureTrace.closed === 1 && document.getElementById("tmk-live-connect").textContent.includes("Connect")', 'Manual disconnect failed');
  await clickConnect();
  await until('fixtureTrace.chosen === 2 && document.getElementById("tmk-live-connect").textContent === "Disconnect"', 'Reconnect failed');
  await evaluate('fixtureDisconnect()');
  await until('document.getElementById("tmk-live-announcement").textContent.includes("Live status ended")', 'Disconnect left stale live status');
  await evaluate('fixtureTrace.wrongIdentity = true');
  const previous = await evaluate('fixtureTrace.requests.length');
  await clickConnect();
  await until('document.getElementById("tmk-live-announcement").textContent.includes("matching Rynk identity")', 'Wrong identity was accepted');
  if ((await evaluate('fixtureTrace.requests.slice(' + previous + ')')).join() !== '1,10') throw new Error('Telemetry attempted after identity mismatch');

  // The 0.x wire changes are incompatible: reject 0.3 before reading identity or telemetry.
  await evaluate('fixtureTrace.wrongIdentity = false; fixtureTrace.protocolMinor = 3');
  let beforeMismatch = await evaluate('fixtureTrace.requests.length');
  await clickConnect();
  await until('document.getElementById("tmk-live-announcement").textContent.includes("Keyboard uses Rynk 0.3; this Workbench uses 0.4")', 'Old protocol was accepted or unclear');
  if ((await evaluate('fixtureTrace.requests.slice(' + beforeMismatch + ')')).join() !== '1') throw new Error('Read after version mismatch');
  if (!(await evaluate('document.getElementById("tmk-live-announcement").textContent.includes("Do not reset or erase")'))) throw new Error('Missing safe mismatch guidance');
  // Even a matching probe must not permit an old connection payload.
  await evaluate('fixtureTrace.protocolMinor = 4; fixtureTrace.oldConnection = true');
  beforeMismatch = await evaluate('fixtureTrace.requests.length');
  await clickConnect();
  await until('document.getElementById("tmk-live-announcement").textContent.includes("unexpected status")', 'Old connection payload was accepted');
  if ((await evaluate('fixtureTrace.requests.slice(' + beforeMismatch + ')')).join() !== '1,10,10,2049,2051,1794') throw new Error('Read after malformed 0.4 connection reply');

  await send('Page.removeScriptToEvaluateOnNewDocument', fixtureMode);
  await send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(navigator, 'hid', { value: undefined });" });
  await send('Page.navigate', { url });
  let loaded;
  for (let i = 0; i < 40 && !loaded; i++) {
    loaded = (await send('Runtime.evaluate', { expression: 'document.getElementById("boot")?.hidden === true', returnByValue: true })).result.value;
    if (!loaded) await wait(150);
  }
  if (!loaded) throw new Error('WASM canvas did not finish booting');
  if (!await evaluate('document.getElementById("tmk-live-toolbar").hidden')) throw new Error('Unsupported browser showed live controls');
  await send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
  await wait(200);
  const before = await png();
  await writeFile(out + '-desktop.png', Buffer.from(before, 'base64'));
  await click(230, 80);
  await wait(150);
  await send('Input.insertText', { text: 'to:symbols' });
  await wait(200);
  const firstResult = await png();
  await key('ArrowDown', 'ArrowDown', 40);
  await wait(200);
  const keyboardPreview = await png();
  if (before === firstResult || firstResult === keyboardPreview) throw new Error('Result preview did not move');
  await writeFile(out + '-search.png', Buffer.from(keyboardPreview, 'base64'));
  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 160, y: 108 });
  await wait(200);
  if (keyboardPreview === await png()) throw new Error('Pointer hover did not move board preview');
  await key('Enter', 'Enter', 13);
  await wait(200);
  await writeFile(out + '-selection.png', Buffer.from(await png(), 'base64'));

  await send('Emulation.setDeviceMetricsOverride', { width: 1920, height: 1080, deviceScaleFactor: 1, mobile: false });
  await send('Page.navigate', { url });
  await until('document.getElementById("boot")?.hidden === true', 'Wide WASM view did not boot');
  await wait(200);
  await writeFile(out + '-wide.png', Buffer.from(await png(), 'base64'));

  await send('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: true });
  await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 2 });
  await send('Page.navigate', { url });
  await until('document.getElementById("boot")?.hidden === true', 'Mobile WASM view did not boot');
  await wait(250);
  const size = await evaluate('[innerWidth, document.getElementById("tmk-canvas").clientWidth]');
  if (size.some(width => width !== 390) || errors.length) throw new Error(JSON.stringify({ size, errors }));
  const phone = await png();
  await writeFile(out + '-phone.png', Buffer.from(phone, 'base64'));
  await tap(214, 185);
  await wait(200);
  const zoom = await png();
  if (zoom === phone) throw new Error('Touch zoom did not redraw');
  await writeFile(out + '-zoom.png', Buffer.from(zoom, 'base64'));
  await tap(154, 185); // reset
  await tap(76, 137); // Symbols chip
  await tap(269, 310); // Enter on the actual CAD geometry
  await wait(250);
  const sheet = await png();
  await writeFile(out + '-sheet.png', Buffer.from(sheet, 'base64'));
  if (sheet === phone) throw new Error('Touch selection did not redraw');
  await tap(202, 642); // alternate hold key
  await wait(250);
  const alternative = await png();
  if (alternative === sheet) throw new Error('The alternate route did not change the board and steps');
  await writeFile(out + '-alternate.png', Buffer.from(alternative, 'base64'));
  await tap(169, 593); // close the sheet
  await wait(200);
  if (alternative === await png()) throw new Error('Closing the sheet did not clear selection');
  if (errors.length) throw new Error(JSON.stringify(errors));
  // Browser appearance is origin-local. Check actual rendering of an exact
  // persisted shared key and both system color-scheme modes; no device writes.
  await evaluate('localStorage.setItem("tmk-workbench-theme-v1","miasma")');
  await send('Page.navigate', { url });
  await until('document.getElementById("boot")?.hidden === true', 'Explicit theme did not boot');
  await wait(300);
  const miasma = await png();
  await writeFile(out + '-theme-miasma.png', Buffer.from(miasma, 'base64'));
  if (await evaluate('localStorage.getItem("tmk-workbench-theme-v1")') !== 'miasma') throw new Error('Local explicit theme was not retained');
  await evaluate('localStorage.setItem("tmk-workbench-theme-v1","system")');
  await send('Emulation.setEmulatedMedia', {features:[{name:'prefers-color-scheme',value:'light'}]});
  await send('Page.navigate', { url });
  await until('document.getElementById("boot")?.hidden === true', 'System theme did not boot');
  await wait(300);
  const systemLight = await png();
  await writeFile(out + '-theme-system-light.png', Buffer.from(systemLight, 'base64'));
  await send('Emulation.setEmulatedMedia', {features:[{name:'prefers-color-scheme',value:'dark'}]});
  await wait(2300);
  const systemDark = await png();
  await writeFile(out + '-theme-system-dark.png', Buffer.from(systemDark, 'base64'));
  if (miasma===systemLight || systemLight===systemDark) throw new Error('Actual browser theme did not change');
  if (errors.length) throw new Error(JSON.stringify(errors));
  console.log('Chromium passed typed telemetry, identity refusal, disconnect, offline, desktop result navigation, touch interaction and shared appearance');

  }
} finally {
  if (chrome.exitCode === null && chrome.signalCode === null) {
    try {
      await send('Browser.close', {}, true);
    } catch {
      chrome.kill();
    }
  }
  // Browser.close can acknowledge before shutdown completes. Bound the
  // process wait too, and kill only this test's Chromium if necessary.
  let closed = false;
  await Promise.race([chromeClosed.then(() => { closed = true; }), wait(3000, undefined, { ref: false })]);
  if (!closed) {
    chrome.kill('SIGKILL');
    await chromeClosed;
  }
  await rm(profile, { recursive: true, force: true, maxRetries: 12, retryDelay: 150 });
}
