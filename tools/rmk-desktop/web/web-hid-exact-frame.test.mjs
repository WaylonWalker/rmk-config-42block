// Tests exact inline JS from web_hid.rs, no browser hardware or wasm runtime.
// Rust disposition() is independently covered by its native codec unit test.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
const source = await readFile(process.env.TMK_WEB_HID_SOURCE || new URL('../src/web_hid.rs', import.meta.url), 'utf8');
const js = source.match(/inline_js = r#"([\s\S]*?)"#/)[1];
const { rynkExchange } = await import('data:text/javascript;base64,' + Buffer.from(js).toString('base64'));
const hid = new EventTarget();
Object.defineProperty(globalThis, 'navigator', { configurable: true, value: {hid} });
const frame = raw => {
  const out = [0]; let codeAt = 0, code = 1;
  for (const b of raw) {
    if (!b) { out[codeAt] = code; codeAt = out.length; out.push(0); code=1; }
    else { out.push(b); if (++code===255) { out[codeAt]=code; codeAt=out.length; out.push(0); code=1; } }
  }
  out[codeAt]=code; out.push(0); return out;
};
const wire = (...frames) => {
  const bytes = frames.flat();
  const reports = [];
  for(let i=0; i<bytes.length; i+=32) {
    const report = new Uint8Array(32); report.set(bytes.slice(i,i+32)); reports.push(report);
  }
  return reports;
};
const expected = frame([1,8,255,0,4]); // GetCurrentLayer 0x0801, seq255, postcard Ok(4)
const stale = frame([1,8,254,0,3]);    
const other = frame([3,8,255,0,1,1,1,87]); // GetBatteryStatus 0x0803, seq255
function disposition(seq=255) {
  return bytes => {
    const raw = []; const end = bytes.length-1;
    for(let i=0;i<end;) {
      const code=bytes[i++];
      if(!code||i+code-1>end) return 2;
      for(let j=1;j<code;j++)raw.push(bytes[i++]);
      if(code!==255 && i<end) raw.push(0);
    }
    if(raw.length<4)return 2;
    return raw[0]===1 && raw[1]===8 && raw[2]===seq ? 1 : 0;
  };
}
async function exchange(reports, classifier=disposition(), timeout=80, maxBytes=4096) {
  const device = new EventTarget(); device.opened=true;
  let added=0, removed=0, sent=0;
  const add=device.addEventListener.bind(device), remove=device.removeEventListener.bind(device);
  device.addEventListener=(...args)=>{added++;add(...args);};
  device.removeEventListener=(...args)=>{removed++;remove(...args);};
  device.sendReport=async (id, data)=>{
    sent++;
    assert.equal(id,0); assert.equal(data.length,32);
    for(const report of reports) {
      const e=new Event('inputreport');
      Object.defineProperties(e,{reportId:{value:0},data:{value:new DataView(report.buffer)}});
      device.dispatchEvent(e);
    }
  };
  try { return Array.from(await rynkExchange(device,[new Uint8Array(32)],timeout,maxBytes,0,32,classifier)); }
  finally { assert.equal(sent,1); assert.equal(added,1); assert.equal(removed,1); }
}
test('stale + wrong command + matching reply in one 32-byte report', async()=>{
  assert.deepEqual(await exchange(wire(stale,other,expected)),expected);
});
test('unrelated long frame across report boundary and exact reply', async()=>{
  const long=frame([3,8,255,...Array(45).fill(1)]);
  assert.deepEqual(await exchange(wire(long,expected)),expected);
});
test('sequence wrap rejects old 255 before matching zero',async()=>{
  const wrapped=frame([1,8,0,0,4]); 
  assert.deepEqual(await exchange(wire(expected,wrapped),disposition(0)),wrapped);
});
test('wrong-only frame cannot satisfy request',async()=>{
  await assert.rejects(exchange(wire(stale,other)),/timed out/);
});
test('malformed COBS does not get silently accepted',async()=>{
  await assert.rejects(exchange(wire([5,1,0],expected)),/Malformed Rynk frame/);
});
test('unterminated oversize frame rejected',async()=>{
  await assert.rejects(exchange(wire(Array(40).fill(1)),disposition(),80,32),/report limit exceeded/);
});
