// Exercise the real WASM page in Chromium without an HTTP server or keyboard.
import { spawn } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
const [url, out] = process.argv.slice(2);
if (!url || !out) throw new Error('Usage: node smoke.mjs FILE_URL SCREENSHOT_PREFIX');
const profile = await mkdtemp(join(tmpdir(), 'tmk-browser-'));
const chrome = spawn(process.env.TMK_CHROMIUM || 'chromium', ['--headless', '--no-sandbox', '--use-gl=angle',
  '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--allow-file-access-from-files',
  '--remote-debugging-pipe', '--user-data-dir=' + profile, 'about:blank'],
  { stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] });
let serial = 0, data = '', sessionId;
const requests = new Map(), errors = [];
chrome.stdio[4].on('data', (chunk) => {
  data += chunk;
  let delimiter;
  while ((delimiter = data.indexOf('\0')) >= 0) {
    const message = JSON.parse(data.slice(0, delimiter));
    data = data.slice(delimiter + 1);
    if (message.method === 'Runtime.exceptionThrown') errors.push(message.params.exceptionDetails.text);
    requests.get(message.id)?.(message);
  }
});
async function send(method, params = {}, browser = false) {
  const id = ++serial;
  const response = await new Promise((resolve, reject) => {
    const deadline = setTimeout(() => reject(new Error(method + ' timed out')), 4500);
    requests.set(id, (message) => { clearTimeout(deadline); requests.delete(id); resolve(message); });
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
  const trace = { requests: [], chosen: 0, closed: 0, wrongIdentity: false };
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
        1: [0, 0, 3],
        10: info,
        0x801: [0, 3],
        0x803: [0, 1, 1, 1, 87],
        0x702: [0, 3, 1, 1, 1, 0, 1],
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
  const { targetInfos } = await send('Target.getTargets', {}, true);
  ({ sessionId } = await send('Target.attachToTarget', { targetId: targetInfos.find(t => t.type === 'page').targetId, flatten: true }, true));
  await send('Runtime.enable');
  await send('Page.enable');
  await send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 900, deviceScaleFactor: 1, mobile: false });
  const fixtureMode = await send('Page.addScriptToEvaluateOnNewDocument', { source: "(" + fakeHid.toString() + ")()" });
  await send('Page.navigate', { url });
  await until('document.getElementById("boot")?.hidden === true', 'WASM canvas did not finish booting');

  if (await evaluate('fixtureTrace.requests.length !== 0')) throw new Error('Unprompted device read');
  await clickConnect();
  await until('fixtureTrace.requests.includes(0x702) && document.getElementById("tmk-live-connect").textContent === "Disconnect"', 'Live status never arrived');
  const reads = await evaluate('fixtureTrace.requests.slice(0, 6)');
  if (reads.join() !== '1,10,10,2049,2051,1794') throw new Error('Unexpected read sequence: ' + reads);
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
  const before = await png();
  await writeFile(out + '-desktop.png', Buffer.from(before, 'base64'));
  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 100, y: 260 });
  await wait(200);
  const hover = await png();
  if (before === hover) throw new Error('hover did not redraw the results');
  await click(100, 260);
  await wait(200);
  const clicked = await png();
  if (hover === clicked || before === clicked) throw new Error('result did not select a binding');
  await writeFile(out + '-selection.png', Buffer.from(clicked, 'base64'));
  await send('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: true });
  await wait(300);
  const { result } = await send('Runtime.evaluate', { expression: '[innerWidth, document.getElementById("tmk-canvas").clientWidth]', returnByValue: true });
  if (result.value.some(width => width !== 390) || errors.length) throw new Error(JSON.stringify({ size: result.value, errors }));
  await writeFile(out + '-phone.png', Buffer.from(await png(), 'base64'));
  console.log('Chromium passed chooser, typed telemetry, manual and transport disconnect, identity refusal, offline fallback, spatial search and mobile layout');
} finally {
  chrome.kill();
  await new Promise(resolve => chrome.once('exit', resolve));
  await rm(profile, { recursive: true, force: true });
}
