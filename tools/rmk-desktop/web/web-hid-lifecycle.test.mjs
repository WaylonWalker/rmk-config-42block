// Test the exact Rust source's inline WebHID JavaScript with synthetic device objects.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
const source=await readFile(process.env.TMK_WEB_HID_SOURCE || new URL('../src/web_hid.rs',import.meta.url),'utf8');
const js=source.match(/inline_js = r#"([\s\S]*?)"#/)[1];
const {rynkOpen,rynkDisconnect}=await import('data:text/javascript;base64,'+Buffer.from(js).toString('base64'));
const page=0xff14, usage=0x61;
const deferred=()=>{let resolve;const promise=new Promise(r=>{resolve=r;});return {promise,resolve};};
const yieldTurn=()=>new Promise(resolve=>setImmediate(resolve));
test('timed out open remains reserved through late cleanup',async()=>{
  const opening=deferred(), closing=deferred();
  let opens=0, closes=0;
  const device={opened:false,collections:[{usagePage:page,usage}],
    async open(){opens++; if(opens===1)await opening.promise; this.opened=true;},
    async close(){closes++; this.opened=false; await closing.promise;}
  };
  await assert.rejects(rynkOpen(device,page,usage),/timed out/);
  try {
    await assert.rejects(rynkOpen(device,page,usage),/Cannot open/);
    assert.equal(opens,1);
    opening.resolve(); await yieldTurn();
    assert.equal(closes,1);
    assert.equal(device.opened,false);
    await assert.rejects(rynkOpen(device,page,usage),/Cannot open/);
    closing.resolve(); await yieldTurn();
    await rynkOpen(device,page,usage);
    assert.equal(opens,2);
    assert.equal(device.opened,true);
    assert.equal(closes,1);
  } finally {opening.resolve();closing.resolve();}
});
test('timed out close with opened=false remains reserved until actual close settles',async()=>{
  const closing=deferred();let opens=0,closes=0;
  const device={opened:true,collections:[{usagePage:page,usage}],
    async open(){opens++;this.opened=true;},
    async close(){closes++; this.opened=false; await closing.promise;}
  };
  await assert.rejects(rynkDisconnect(device),/timed out/);
  try {
    await assert.rejects(rynkOpen(device,page,usage),/Cannot open/);
    assert.equal(opens,0);closing.resolve();await yieldTurn();
    await rynkOpen(device,page,usage);
    assert.equal(opens,1);assert.equal(closes,1);assert.equal(device.opened,true);
  } finally{closing.resolve();}
});
test('normal open and close still work; reject success-with-open-handle',async()=>{
  let stuck=false;
  const device={opened:false,collections:[{usagePage:page,usage}],
    async open(){this.opened=true;},async close(){if(!stuck)this.opened=false;}
  };
  await rynkOpen(device,page,usage);await rynkDisconnect(device);assert.equal(device.opened,false);
  await rynkOpen(device,page,usage);stuck=true;
  await assert.rejects(rynkDisconnect(device),/still open/);
  await assert.rejects(rynkOpen(device,page,usage),/Cannot open/);
  stuck=false;await rynkDisconnect(device);assert.equal(device.opened,false);
});
