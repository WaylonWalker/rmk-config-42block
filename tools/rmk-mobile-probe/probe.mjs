import {chooseUsb,chooseBle,openUsbLink,openBleLink,readProbe,validSerial} from "./transport.mjs";
import init,{connect} from "./pkg/rynk_wasm.js";
const $=id=>document.getElementById(id);
let active=null,operation=0,ready=false,running=false;
const usbSupported=()=>window.isSecureContext&&Boolean(navigator.usb);
const bleSupported=()=>window.isSecureContext&&Boolean(navigator.bluetooth);
function controls(busy){
  $("usb").disabled=!ready||busy||!usbSupported();
  $("ble").disabled=!ready||busy||!bleSupported();
  $("cancel").disabled=!busy;
}
function show(state,result){$("state").textContent=state;$("result").textContent=typeof result==="string"?result:JSON.stringify(result,(_,value)=>typeof value==="bigint"?String(value):value,2);}
function deadline(promise,ms,label){
  let timer;return Promise.race([promise,new Promise((_,reject)=>{timer=setTimeout(()=>reject(new Error(label+" timed out")),ms);})]).finally(()=>clearTimeout(timer));
}
async function closeActive(){
  const link=active;active=null;
  if(link)try{await deadline(link.close(),3000,"Close");}catch{}
}
async function run(kind){
  if(running)return;
  const id=++operation;
  const expected={product:$("expectedProduct").value.trim(),serial:$("expectedSerial").value.trim()};
  if(expected.serial&&!validSerial(expected.serial)){show("Invalid expected serial","Use the exact printable rynk: serial from your keyboard.");return;}
  running=true;controls(true);show("Waiting for your device choice…","Choose your spare keyboard, or cancel the browser picker.");
  let link=null;
  try{
    // Browser chooser call must be started directly from this click; no
    // auto-connect, polling, or reuse of previously granted devices.
    const device=kind==="usb"?await chooseUsb():await chooseBle($("bleName").value);
    if(id!==operation)return;
    show("Opening selected transport…","No configuration writes. Bluetooth may be blocked for bonded HID devices.");
    link=kind==="usb"?await openUsbLink(device):await openBleLink(device);
    if(id!==operation){await link.close();return;}
    active=link;
    show("Checking pinned Rynk protocol…","Reading identity from the selected keyboard.");
    const client=await deadline(connect(link),12000,"Rynk handshake");
    const result=await deadline(readProbe(client,link,expected),15000,"Identity/status");
    if(id!==operation)return;
    show(result.verified?"Identity verified; read-only status snapshot. Closing connection.":"Identity observed only. Closing connection.",result);
  }catch(error){
    if(id===operation)show("Probe did not complete.",
      String(error?.message||error)+"\n\nNo configuration changes attempted. Check USB data cable, browser support, bonded BLE restrictions, and exact firmware revision.");
  }finally{
    if(link&&active!==link)try{await deadline(link.close(),3000,"Close");}catch{}
    if(id===operation)await closeActive();
    running=false;controls(false);
  }
}
$("usb").addEventListener("click",()=>run("usb"));
$("ble").addEventListener("click",()=>run("ble"));
$("cancel").addEventListener("click",async()=>{
  ++operation;await closeActive();show("Probe closed.","No device status or configuration changes retained.");controls(running);
});
window.addEventListener("pagehide",()=>{++operation;void closeActive();});
$("availability").textContent=window.isSecureContext
  ?"WebUSB: "+(usbSupported()?"available":"unavailable")+" · Web Bluetooth: "+(bleSupported()?"available":"unavailable")
  :"HTTPS secure context required.";
try{await init();ready=true;controls(false);}
catch(error){show("Pinned Rynk WASM failed to load.",String(error?.message||error));controls(false);}
