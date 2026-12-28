import test from "node:test";
import assert from "node:assert/strict";
import {ByteQueue,USB,GATT,findUsbInterface,openUsbLink,openBleLink,chooseUsb,chooseBle,validateIdentity,readProbe} from "./transport.mjs";

const alt=(cls=USB.classCode,sub=USB.subclassCode,proto=USB.protocolCode)=>({
  interfaceClass:cls,interfaceSubclass:sub,interfaceProtocol:proto,alternateSetting:0,
  endpoints:[{type:"bulk",direction:"out",endpointNumber:2},{type:"bulk",direction:"in",endpointNumber:3}],
});
function config(extra=[]){return{configurationValue:1,interfaces:[
  {interfaceNumber:0,alternates:[alt(3,1,1)],alternate:alt(3,1,1)},
  {interfaceNumber:4,alternates:[alt()],alternate:alt()},...extra,
]};}
test("only one exact TMK vendor bulk interface is selected, never HID",()=>{
  const device={vendorId:USB.vendorId,productId:USB.productId,configuration:config()};
  assert.equal(findUsbInterface(device).interfaceNumber,4);
  assert.throws(()=>findUsbInterface({...device,vendorId:0x1234}),/not TMK/);
  assert.throws(()=>findUsbInterface({...device,configuration:config([{interfaceNumber:5,alternates:[alt()]}])}),/exactly one/);
  assert.throws(()=>findUsbInterface({...device,configuration:{configurationValue:1,interfaces:[{interfaceNumber:0,alternates:[alt(3,1,1)]}]}}),/exactly one/);
});
test("USB byte link claims only vendor interface; absorbs zero-length packets; closes",async()=>{
  const calls=[];let reads=0,finishRead;
  const device={vendorId:USB.vendorId,productId:USB.productId,productName:"shortblock",serialNumber:"rynk:abc",
    configuration:config(),opened:false,
    async open(){this.opened=true;calls.push("open");},
    async claimInterface(n){calls.push(["claim",n]);},
    async transferIn(ep,size){calls.push(["in",ep,size]);reads++;
      if(reads===1)return{status:"ok",data:new DataView(new ArrayBuffer(0))};
      if(reads===2)return{status:"ok",data:new DataView(Uint8Array.of(7,8).buffer)};
      return new Promise(resolve=>{finishRead=resolve;});
    },
    async transferOut(ep,data){calls.push(["out",ep,[...data]]);return{status:"ok",bytesWritten:data.length};},
    async releaseInterface(n){calls.push(["release",n]);},
    async close(){this.opened=false;calls.push("close");finishRead?.({status:"ok",data:new DataView(new ArrayBuffer(0))});}
  };
  const link=await openUsbLink(device);
  assert.deepEqual([...await link.recv()],[7,8]);
  await link.send(Uint8Array.of(1,2));
  await link.close();
  assert.deepEqual([...await link.recv()],[]);
  assert.deepEqual(calls.filter(c=>Array.isArray(c)&&c[0]==="claim"),[["claim",4]]);
  assert.deepEqual(calls.filter(c=>Array.isArray(c)&&c[0]==="out"),[["out",2,[1,2]]]);
  assert.ok(calls.some(c=>Array.isArray(c)&&c[0]==="release"&&c[1]===4));
});
test("BLE chooser grants only named device access and custom service, no HID service",async()=>{
  let options;const nav={bluetooth:{async requestDevice(value){options=value;return{};}}};
  await chooseBle("shortblock",nav);
  assert.deepEqual(options,{filters:[{namePrefix:"shortblock"}],optionalServices:[GATT.service]});
  await assert.rejects(()=>chooseBle("",nav),/Enter/);
  let usbOptions;await chooseUsb({usb:{async requestDevice(value){usbOptions=value;return{};}}});
  assert.deepEqual(usbOptions,{filters:[USB]});
});
test("BLE byte link uses exact custom service, 20-byte sequential writes, buffered notification copies and EOF",async()=>{
  const calls=[],listeners=new Map();
  const input={properties:{notify:true},addEventListener(n,f){listeners.set(n,f);},removeEventListener(n){listeners.delete(n);},
    async startNotifications(){calls.push("notify");},async stopNotifications(){calls.push("stop-notify");}};
  const output={properties:{write:true},async writeValueWithResponse(data){calls.push(["write",[...data]]);}};
  const device={name:"shortblock_2",addEventListener(n,f){listeners.set(n,f);},removeEventListener(n){listeners.delete(n);},gatt:{
    connected:false,async connect(){this.connected=true;calls.push("gatt-connect");return{async getPrimaryService(uuid){
      assert.equal(uuid,GATT.service);return{async getCharacteristic(id){if(id===GATT.input)return input;if(id===GATT.output)return output;throw Error("wrong characteristic");}};}}},
    disconnect(){this.connected=false;calls.push("gatt-disconnect");}
  }};
  const link=await openBleLink(device);
  await link.send(Uint8Array.from({length:45},(_,i)=>i));
  assert.deepEqual(calls.filter(c=>Array.isArray(c)).map(c=>c[1].length),[20,20,5]);
  const bytes=Uint8Array.of(3,4,5);listeners.get("characteristicvaluechanged")({target:{value:new DataView(bytes.buffer,1,2)}});
  bytes[1]=99;assert.deepEqual([...await link.recv()],[4,5]);
  const waiting=link.recv();await link.close();assert.deepEqual([...await waiting],[]);
  assert.ok(calls.includes("gatt-disconnect"));
});
test("bounded byte queue fail-closed and EOF only on close",async()=>{
  const q=new ByteQueue();let done=false;const waiting=q.recv().then(x=>{done=true;return x;});
  q.push(new Uint8Array(0));await Promise.resolve();assert.equal(done,false);
  q.push(Uint8Array.of(7));assert.deepEqual([...await waiting],[7]);
  q.push(new Uint8Array(129*1024));await assert.rejects(()=>q.recv(),/buffer limit/);
  const q2=new ByteQueue();let pending=q2.recv();q2.end();assert.deepEqual([...await pending],[]);
});
const info={vendor_id:USB.vendorId,product_id:USB.productId,product_name:"shortblock",serial_number:"rynk:abc",rmk_version:{major:0}};
test("identity mismatch stops before additional status; exact BLE expected tuple required",async()=>{
  const usb={kind:"usb",descriptorSerial:"rynk:abc",descriptorProduct:"shortblock"};
  assert.equal(validateIdentity(info,usb),true);
  assert.throws(()=>validateIdentity({...info,serial_number:"rynk:wrong"},usb),/disagree/);
  assert.throws(()=>validateIdentity({...info,product_id:1},usb),/not an expected/);
  const calls=[];
  const client=new Proxy({}, {get(_,name){return async()=>{calls.push(name);if(name==="get_device_info")return info;return 0;};}});
  let result=await readProbe(client,{kind:"ble"},{});
  assert.equal(result.verified,false);assert.equal(result.status,null);assert.deepEqual(calls,["get_device_info"]);
  calls.length=0;
  await assert.rejects(()=>readProbe(client,{kind:"ble"},{product:"shortblock",serial:"rynk:wrong"}),/serial/);
  assert.deepEqual(calls,["get_device_info"]);
  calls.length=0;
  result=await readProbe(client,{kind:"ble"},{product:"shortblock",serial:"rynk:abc"});
  assert.equal(result.verified,true);
  assert.deepEqual(calls,["get_device_info","get_version","get_current_layer","get_battery_status","get_connection_status","get_wpm"]);
});
