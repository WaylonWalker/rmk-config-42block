import {chooseUsb,chooseBle,openUsbLink,openBleLink,readProbe,validSerial,bounded} from "./transport.mjs";
import init,{connect} from "./pkg/rynk_wasm.js";
const $=id=>document.getElementById(id);
let active=null,operation=0,ready=false,running=false,reloadRequired=false;
function requireReload(){reloadRequired=true;controls(running);}
const usbSupported=()=>window.isSecureContext&&Boolean(navigator.usb);
const bleSupported=()=>window.isSecureContext&&Boolean(navigator.bluetooth);
function controls(busy){
  $("usb").disabled=!ready||busy||reloadRequired||!usbSupported();
  $("ble").disabled=!ready||busy||reloadRequired||!bleSupported();
  $("cancel").disabled=!busy;
}
function show(state,result){$("state").textContent=state;$("result").textContent=typeof result==="string"?result:JSON.stringify(result,(_,value)=>typeof value==="bigint"?String(value):value,2);}
function closeActive(){
  const task=active;active=null;
  task?.controller.abort(new Error("Probe closed"));
  return task?.link?.close();
}
async function run(kind){
  if(running||reloadRequired)return;
  const id=++operation;
  const expected={product:$("expectedProduct").value.trim(),serial:$("expectedSerial").value.trim()};
  if(expected.serial&&!validSerial(expected.serial)){show("Invalid expected serial","Use the exact printable rynk: serial from your keyboard.");return;}
  running=true;controls(true);show("Waiting for your device choice…","Choose your spare keyboard, or cancel the browser picker.");
  const controller=new AbortController(),task={controller,link:null};
  active=task;let link=null;
  try{
    // Browser chooser call must be started directly from this click; no
    // auto-connect, polling, or reuse of previously granted devices.
    const device=kind==="usb"?await chooseUsb():await chooseBle($("bleName").value);
    if(id!==operation)return;
    show("Opening selected transport…","No configuration writes. Bluetooth may be blocked for bonded HID devices.");
    link=kind==="usb"?await openUsbLink(device,{signal:controller.signal,onAbandon:requireReload}):await openBleLink(device,{signal:controller.signal,onAbandon:requireReload});
    if(id!==operation){await link.close();return;}
    task.link=link;
    show("Checking pinned Rynk protocol…","Reading identity from the selected keyboard.");
    const client=await bounded(()=>connect(link),{signal:controller.signal,ms:12000,label:"Rynk handshake",onAbandon:requireReload});
    const result=await bounded(()=>readProbe(client,link,expected),{signal:controller.signal,ms:15000,label:"Identity/status",onAbandon:requireReload});
    if(id!==operation)return;
    show(result.verified?"Identity verified; read-only status snapshot. Closing connection.":"Identity observed only. Closing connection.",result);
  }catch(error){
    if(id===operation)show("Probe did not complete.",
      String(error?.message||error)+"\n\nNo configuration changes attempted. Check USB data cable, browser support, bonded BLE restrictions, and exact firmware revision.");
  }finally{
    controller.abort(new Error("Probe finished"));
    if(link)await link.close();
    if(active===task)active=null;
    running=false;controls(false);
    if(reloadRequired)$("state").textContent+=" Reload this page before retrying; an earlier browser operation may still be closing.";
  }
}
$("usb").addEventListener("click",()=>run("usb"));
$("ble").addEventListener("click",()=>run("ble"));
$("cancel").addEventListener("click",async()=>{
  ++operation;await closeActive();show("Probe closed.","No device status or configuration changes retained. If the browser chooser remains open, dismiss it before trying again.");controls(running);
  if(reloadRequired)$("state").textContent+=" Reload this page before retrying; an earlier browser operation may still be closing.";
});
window.addEventListener("pagehide",()=>{++operation;void closeActive();});
$("availability").textContent=window.isSecureContext
  ?"WebUSB: "+(usbSupported()?"available":"unavailable")+" · Web Bluetooth: "+(bleSupported()?"available":"unavailable")
  :"HTTPS secure context required.";
try{await init();ready=true;controls(false);}
catch(error){show("Pinned Rynk WASM failed to load.",String(error?.message||error));controls(false);}
