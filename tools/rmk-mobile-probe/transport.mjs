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
export async function openUsbLink(device) {
  const match=findUsbInterface(device),queue=new ByteQueue();
  let claimed=false,closing=false;
  const close=async()=>{
    if(closing)return;
    closing=true;queue.end();
    if(claimed)try{await device.releaseInterface(match.interfaceNumber);}catch{}
    try{if(device.opened)await device.close();}catch{}
  };
  try{
    await device.open();
    if(!device.configuration)await device.selectConfiguration(match.configurationValue);
    // Recheck active descriptors after opening; never switch an already active configuration.
    const active=findUsbInterface(device);
    if(active.configurationValue!==match.configurationValue||active.interfaceNumber!==match.interfaceNumber||
       active.alternateSetting!==match.alternateSetting||active.epIn!==match.epIn||active.epOut!==match.epOut)
      throw new Error("USB interface changed while opening");
    await device.claimInterface(match.interfaceNumber);claimed=true;
    const intf=device.configuration.interfaces.find(i=>i.interfaceNumber===match.interfaceNumber);
    if(intf.alternate?.alternateSetting!==match.alternateSetting)
      await device.selectAlternateInterface(match.interfaceNumber,match.alternateSetting);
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
      kind:"usb", label:device.productName||"TMK USB device", descriptorSerial:device.serialNumber||"",
      descriptorProduct:device.productName||"",
      async send(bytes){
        if(closing||queue.closed)throw new Error("USB link closed");
        const data=new Uint8Array(bytes);
        const result=await device.transferOut(match.epOut,data);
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
export async function openBleLink(device){
  const queue=new ByteQueue();
  let input=null,output=null,closing=false;
  const notification=event=>{
    const value=event.target.value;
    if(value?.byteLength)queue.push(new Uint8Array(value.buffer,value.byteOffset,value.byteLength));
  };
  const disconnected=()=>queue.end();
  const close=async()=>{
    if(closing)return;
    closing=true;queue.end();device.removeEventListener("gattserverdisconnected",disconnected);
    if(input){input.removeEventListener("characteristicvaluechanged",notification);try{if(device.gatt.connected)await input.stopNotifications();}catch{}}
    try{if(device.gatt.connected)device.gatt.disconnect();}catch{}
  };
  device.addEventListener("gattserverdisconnected",disconnected);
  try{
    const server=await device.gatt.connect(); // user selected, no explicit bond/pair operation
    const service=await server.getPrimaryService(GATT.service);
    input=await service.getCharacteristic(GATT.input);
    output=await service.getCharacteristic(GATT.output);
    if(!input.properties.notify||!output.properties.write||typeof output.writeValueWithResponse!=="function")
      throw new Error("Missing expected encrypted Rynk characteristic properties");
    input.addEventListener("characteristicvaluechanged",notification);
    await input.startNotifications();
    return {
      kind:"ble",label:device.name||"Selected BLE device",
      async send(bytes){
        if(closing||queue.closed)throw new Error("BLE link closed");
        // Safe ATT-minimum payload; acknowledgements make failures visible.
        for(let off=0;off<bytes.length;off+=20){
          if(closing||queue.closed)throw new Error("BLE link closed");
          await output.writeValueWithResponse(new Uint8Array(bytes.subarray(off,off+20)));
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
      (link.descriptorProduct&&info.product_name!==link.descriptorProduct))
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
