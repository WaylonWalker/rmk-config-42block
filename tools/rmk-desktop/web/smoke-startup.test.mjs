// Synthetic CDP process exercises the startup-only entrypoint. Not WASM smoke.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { mkdtemp, writeFile, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
const run = promisify(execFile);
const smoke = fileURLToPath(new URL('./smoke.mjs', import.meta.url));
async function fixture(mode) {
  const dir = await mkdtemp(join(tmpdir(), 'tmk-cdp-test-'));
  const fake = join(dir, 'fake-browser.mjs');
  await writeFile(fake, '#!/usr/bin/env node\n' + String.raw`
import fs from 'node:fs';
const mode = process.env.FAKE_CDP;
if (mode === 'early') { console.error('synthetic launch failure'); process.exit(9); }
let data = '';
const input = fs.createReadStream(null, {fd:3}); 
const out = fs.createWriteStream(null, {fd:4});
input.on('data', chunk => {
  data += chunk; let at;
  while ((at = data.indexOf('\0')) >= 0) {
    const m = JSON.parse(data.slice(0, at)); data = data.slice(at+1);
    const reply = result => out.write(JSON.stringify({id:m.id,result})+'\0');
    switch (m.method) {
      case 'Browser.getVersion': 
        if(mode !== 'hang') setTimeout(() => reply({product:'fake', protocolVersion:'1.3'}), mode === 'slow' ? 6000 : 0); 
        break;
      case 'Target.getTargets': reply({targetInfos:[{type:'page',targetId:'fake-page'}]}); break;
      case 'Target.attachToTarget': reply({sessionId:'fake-session'}); break;
      case 'Runtime.enable': case 'Page.enable': reply({}); break;
      case 'Runtime.evaluate': if(mode !== 'late')reply({result:{value:'about:blank'}}); break;
      case 'Browser.close': reply({}); setTimeout(() => process.exit(0), 20); break;
      default: process.exit(8);
    }
  }
});
`, {mode:0o700});
  try {
    return await run(process.execPath, [smoke,'about:blank',join(dir,'result'),'--startup-only'], {env:{...process.env,TMK_CHROMIUM:fake,FAKE_CDP:mode},timeout:38000});
  } finally { await rm(dir,{recursive:true,force:true}); }
}
test('cold first handshake after previous 4.5s boundary', async()=>{
  const r=await fixture('slow'); assert.match(r.stdout,/CDP ready/);
});
test('launch failure exits immediately and preserves diagnostics', async()=>{
  const start=Date.now();
  await assert.rejects(fixture('early'), e=>/synthetic launch failure/.test(e.stderr) && /Chromium (exited|CDP)/.test(e.stderr));
  assert.ok(Date.now()-start < 5000);
});
test('subsequent CDP deadline remains 4.5s', async()=>{
  const start=Date.now();
  await assert.rejects(fixture('late'), e=>/Runtime.evaluate timed out/.test(e.stderr));
  assert.ok(Date.now()-start < 10000);
});
test('unresponsive CDP never passes readiness', async()=>{
  await assert.rejects(fixture('hang'),e=>/Browser.getVersion timed out/.test(e.stderr));
});
