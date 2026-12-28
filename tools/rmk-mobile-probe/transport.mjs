// Browser byte transport only; Rynk framing, typing and handshake are in pinned WASM.
export const USB = Object.freeze({vendorId:0x4c4b,productId:0x4643,classCode:0xff,subclassCode:0x52,protocolCode:0x52});
export const GATT = Object.freeze({
  service:"10900067-537f-4f0a-9b55-929e271f61ab",
  input:"80f9319b-0c74-43a5-9738-c59d6dda3db9",
  output:"19802524-6f90-4346-93c2-63dbc509ab55",
});
const MAX_QUEUE=128*1024;
export class ByteQueue {
  constructor(){this.items=[];this.bytes=0;this.closed=false;this.error=null;this.wake=null;}
  push(value){
    if(this.closed || !value.byteLength)return;
    const copy=new Uint8Array(value);
    if(this.bytes+copy.byteLength>MAX_QUEUE){this.end(new Error("Receive buffer limit"));return;}
    this.items.push(copy);this.bytes+=copy.byteLength;this.signal();
  }
  signal(){const wake=this.wake;this.wake=null;wake?.();}
  end(error=null){if(this.closed)return;this.closed=true;this.error=error;this.items=[];this.bytes=0;this.signal();}
  async recv(){
    while(!this.items.length&&!this.closed){
      if(this.wake)throw new Error("Overlapping byte reads");
      await new Promise(resolve=>{this.wake=resolve;});
    }
    if(this.error)throw this.error;
    if(!this.items.length)return new Uint8Array(0); // EOF only, never a USB ZLP
    const data=this.items.shift();this.bytes-=data.byteLength;return data;
  }
}
// Browser device APIs are not abortable. Bound our wait and tear down any
// operation that completes late; AbortSignal ends the logical link immediately.
export function bounded(work,{signal,ms=5000,label="Transport operation",late,onAbandon}={}){
  if(signal?.aborted)return Promise.reject(signal.reason||new Error("Cancelled"));
  return new Promise((resolve,reject)=>{
    let done=false,started=false;
    const finish=(fn,value)=>{
      if(done)return false;
      done=true;clearTimeout(timer);signal?.removeEventListener("abort",abort);fn(value);return true;
    };
    const abandon=error=>{if(finish(reject,error)&&started)onAbandon?.();};
    const abort=()=>abandon(signal.reason||new Error("Cancelled"));
    const timer=setTimeout(()=>abandon(new Error(label+" timed out")),ms);
    signal?.addEventListener("abort",abort,{once:true});
    Promise.resolve().then(()=>{
      if(signal?.aborted)throw signal.reason||new Error("Cancelled");
      started=true;return work();
    }).then(value=>{
      if(!finish(resolve,value)&&late)Promise.resolve().then(late).catch(()=>{});
    },error=>finish(reject,error));
  });
}
const quiet=(work,ms,onAbandon,onError)=>bounded(work,{ms,label:"Cleanup",onAbandon}).catch(()=>onError?.());
function usbMatches(device){
  return device.vendorId===USB.vendorId&&device.productId===USB.productId;
}
export function findUsbInterface(device) {
  if(!usbMatches(device))throw new Error("Selected device is not TMK USB VID/PID");
  const configs=device.configuration?[device.configuration]:device.configurations;
  const matches=[];
  for(const config of configs)for(const intf of config.interfaces)for(const alt of intf.alternates){
    if(alt.interfaceClass!==USB.classCode||alt.interfaceSubclass!==USB.subclassCode||alt.interfaceProtocol!==USB.protocolCode)continue;
    const ins=alt.endpoints.filter(e=>e.type==="bulk"&&e.direction==="in");
    const outs=alt.endpoints.filter(e=>e.type==="bulk"&&e.direction==="out");
    if(ins.length===1&&outs.length===1)matches.push({
      configurationValue:config.configurationValue,interfaceNumber:intf.interfaceNumber,
      alternateSetting:alt.alternateSetting,epIn:ins[0].endpointNumber,epOut:outs[0].endpointNumber,
    });
  }
  if(matches.length!==1)throw new Error("Expected exactly one Rynk vendor bulk interface; no HID claim");
  return matches[0];
}
export async function openUsbLink(device,{signal,stepMs=5000,cleanupMs=600,onAbandon}={}) {
  const match=findUsbInterface(device),queue=new ByteQueue();
  let claimed=false,closing=false,closed=null;
  // Must also run after an abandoned open/claim completes late.
  const tearDown=async()=>{
    try{if(claimed)await quiet(()=>device.releaseInterface(match.interfaceNumber),cleanupMs,onAbandon);}
    finally{await quiet(()=>device.close(),cleanupMs,onAbandon,onAbandon);}
  };
  const close=()=>{
    if(closed)return closed;
    closing=true;queue.end();signal?.removeEventListener("abort",close);
    closed=tearDown();return closed;
  };
  const step=(work,label,late=tearDown)=>bounded(work,{signal,ms:stepMs,label,late,onAbandon});
  signal?.addEventListener("abort",close,{once:true});
  try{
    await step(()=>device.open(),"USB open");
    if(!device.configuration)await step(()=>device.selectConfiguration(match.configurationValue),"USB configuration");
    const active=findUsbInterface(device);
    if(active.configurationValue!==match.configurationValue||active.interfaceNumber!==match.interfaceNumber||
       active.alternateSetting!==match.alternateSetting||active.epIn!==match.epIn||active.epOut!==match.epOut)
      throw new Error("USB interface changed while opening");
    await step(async()=>{await device.claimInterface(match.interfaceNumber);claimed=true;},"USB claim");
    const intf=device.configuration.interfaces.find(i=>i.interfaceNumber===match.interfaceNumber);
    if(intf.alternate?.alternateSetting!==match.alternateSetting)
      await step(()=>device.selectAlternateInterface(match.interfaceNumber,match.alternateSetting),"USB alternate");
    if(closing||signal?.aborted)throw new Error("Cancelled");
    (async()=>{
      try{
        while(!closing){
          const result=await device.transferIn(match.epIn,4096);
          if(result.status!=="ok")throw new Error("USB read "+result.status);
          if(result.data?.byteLength)queue.push(new Uint8Array(result.data.buffer,result.data.byteOffset,result.data.byteLength));
          if(queue.closed)break;
        }
      }catch(e){if(!closing)queue.end(e);}
    })();
    return {
      kind:"usb",label:device.productName||"TMK USB device",descriptorSerial:device.serialNumber||"",
      descriptorProduct:device.productName||"",
      async send(bytes){
        if(closing||queue.closed)throw new Error("USB link closed");
        const data=new Uint8Array(bytes);
        const result=await step(()=>device.transferOut(match.epOut,data),"USB request");
        if(result.status!=="ok"||result.bytesWritten!==data.byteLength)throw new Error("USB short or failed write");
      },
      recv:()=>queue.recv(),close,
    };
  }catch(e){await close();throw e;}
}
export async function chooseUsb(navigatorObject=navigator){
  if(!navigatorObject.usb)throw new Error("WebUSB unavailable; use Android Chrome or desktop Chromium");
  return navigatorObject.usb.requestDevice({filters:[{...USB}]});
}
export async function chooseBle(namePrefix,navigatorObject=navigator){
  if(!navigatorObject.bluetooth)throw new Error("Web Bluetooth unavailable in this browser");
  const prefix=namePrefix.trim();
  if(!prefix||prefix.length>64)throw new Error("Enter the keyboard name shown in Bluetooth settings");
  // Pinned firmware does not advertise the custom service, so filter by
  // user-supplied name and request permission only for its custom UUID.
  return navigatorObject.bluetooth.requestDevice({filters:[{namePrefix:prefix}],optionalServices:[GATT.service]});
}
export async function openBleLink(device,{signal,stepMs=5000,cleanupMs=600,onAbandon}={}){
  const queue=new ByteQueue();
  let input=null,output=null,closing=false,closed=null;
  const notification=event=>{
    const value=event.target.value;
    if(value?.byteLength)queue.push(new Uint8Array(value.buffer,value.byteOffset,value.byteLength));
  };
  const disconnected=()=>queue.end();
  const tearDown=async()=>{
    try{
      if(input){
        input.removeEventListener("characteristicvaluechanged",notification);
        if(device.gatt.connected)await quiet(()=>input.stopNotifications(),cleanupMs,onAbandon);
      }
    }finally{try{device.gatt.disconnect();}catch{onAbandon?.();}}
  };
  const close=()=>{
    if(closed)return closed;
    closing=true;queue.end();device.removeEventListener("gattserverdisconnected",disconnected);
    signal?.removeEventListener("abort",close);closed=tearDown();return closed;
  };
  const step=(work,label)=>bounded(work,{signal,ms:stepMs,label,late:tearDown,onAbandon});
  device.addEventListener("gattserverdisconnected",disconnected);
  signal?.addEventListener("abort",close,{once:true});
  try{
    const server=await step(()=>device.gatt.connect(),"BLE connection");
    const service=await step(()=>server.getPrimaryService(GATT.service),"BLE service discovery");
    input=await step(()=>service.getCharacteristic(GATT.input),"BLE input discovery");
    output=await step(()=>service.getCharacteristic(GATT.output),"BLE output discovery");
    if(!input.properties.notify||!output.properties.write||typeof output.writeValueWithResponse!=="function")
      throw new Error("Missing expected encrypted Rynk characteristic properties");
    input.addEventListener("characteristicvaluechanged",notification);
    await step(()=>input.startNotifications(),"BLE notifications");
    if(closing||signal?.aborted)throw new Error("Cancelled");
    return {
      kind:"ble",label:device.name||"Selected BLE device",
      async send(bytes){
        if(closing||queue.closed)throw new Error("BLE link closed");
        for(let off=0;off<bytes.length;off+=20){
          if(closing||queue.closed)throw new Error("BLE link closed");
          await step(()=>output.writeValueWithResponse(new Uint8Array(bytes.subarray(off,off+20))),"BLE request");
        }
      },
      recv:()=>queue.recv(),close,
    };
  }catch(e){await close();throw e;}
}
export function validSerial(value){
  return typeof value==="string"&&/^rynk:[!-~]{1,27}$/.test(value)&&value.slice(5).toLowerCase()!=="rmk";
}
export function validateIdentity(info,link,expected={}){
  if(!info||info.vendor_id!==USB.vendorId||info.product_id!==USB.productId||
    typeof info.product_name!=="string"||!info.product_name.trim()||!validSerial(info.serial_number))
    throw new Error("Response is not an expected TMK Rynk identity");
  if(expected.product&&info.product_name!==expected.product)throw new Error("Expected product does not match reported identity");
  if(expected.serial&&info.serial_number!==expected.serial)throw new Error("Expected serial does not match reported identity");
  if(link.kind==="usb"){
    if(!validSerial(link.descriptorSerial)||info.serial_number!==link.descriptorSerial||
      (!link.descriptorProduct||info.product_name!==link.descriptorProduct))
      throw new Error("USB descriptor and Rynk protocol identity disagree");
    return true;
  }
  // A BLE chooser label isn't physical identity. Only an explicit exact
  // expected product+serial permits reading the additional status snapshot.
  return Boolean(expected.product&&expected.serial);
}
export async function readProbe(client,link,expected={}){
  const info=await client.get_device_info();
  const verified=validateIdentity(info,link,expected);
  const result={identity:{product:info.product_name,serial:info.serial_number,rmk_version:info.rmk_version},verified,status:null};
  if(!verified)return result;
  const status={};
  for(const [name,method] of [["protocol","get_version"],["layer","get_current_layer"],["battery","get_battery_status"],["connection","get_connection_status"],["wpm","get_wpm"]]){
    try{status[name]=await client[method]();}catch(e){status[name]={unavailable:String(e?.name||"Request failed")};}
  }
  result.status=status;return result;
}
