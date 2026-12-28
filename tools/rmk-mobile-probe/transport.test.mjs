import test from "node:test";
import assert from "node:assert/strict";
import {ByteQueue,USB,GATT,findUsbInterface,openUsbLink,openBleLink,chooseUsb,chooseBle,validateIdentity,readProbe,bounded} from "./transport.mjs";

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
const tick=()=>new Promise(resolve=>setTimeout(resolve,10));
test("cancel during pending USB open and clean up a late completion",async()=>{
  let finishOpen,closes=0,claims=0;
  const device={vendorId:USB.vendorId,productId:USB.productId,configuration:config(),opened:false,
    async open(){await new Promise(resolve=>{finishOpen=resolve;});this.opened=true;},
    async claimInterface(){claims++;},
    async close(){closes++;this.opened=false;}
  };
  const controller=new AbortController();
  const opening=openUsbLink(device,{signal:controller.signal,stepMs:100,cleanupMs:10});
  await tick();controller.abort(new Error("Cancelled"));
  await assert.rejects(opening,/Cancelled/);
  finishOpen();await tick();
  assert.equal(device.opened,false);assert.equal(claims,0);assert.ok(closes>=2);
});
test("pending USB release is bounded and cannot prevent close",async()=>{
  let closed=false;
  const device={vendorId:USB.vendorId,productId:USB.productId,configuration:config(),
    async open(){},async claimInterface(){},async transferIn(){return new Promise(()=>{});},
    async releaseInterface(){return new Promise(()=>{});},async close(){closed=true;}
  };
  const link=await openUsbLink(device,{cleanupMs:10});
  const read=link.recv();await link.close();assert.equal(closed,true);
  assert.deepEqual([...await read],[]);
});
test("late BLE connect is disconnected after cancellation",async()=>{
  let finishConnect,disconnects=0,discovery=0;
  const device={addEventListener(){},removeEventListener(){},gatt:{
    connected:false,async connect(){await new Promise(resolve=>{finishConnect=resolve;});this.connected=true;return{
      async getPrimaryService(){discovery++;}};},
    disconnect(){this.connected=false;disconnects++;}
  }};
  const controller=new AbortController();
  const opening=openBleLink(device,{signal:controller.signal,stepMs:100,cleanupMs:10});
  await tick();controller.abort(new Error("Cancelled"));await assert.rejects(opening,/Cancelled/);
  finishConnect();await tick();assert.equal(device.gatt.connected,false);
  assert.equal(discovery,0);assert.ok(disconnects>=2);
});
test("pending BLE notification stop cannot prevent disconnect",async()=>{
  let disconnected=false;
  const input={properties:{notify:true},addEventListener(){},removeEventListener(){},
    async startNotifications(){},async stopNotifications(){return new Promise(()=>{});}};
  const output={properties:{write:true},async writeValueWithResponse(){}};
  const device={addEventListener(){},removeEventListener(){},gatt:{
    connected:true,async connect(){return{async getPrimaryService(){return{async getCharacteristic(id){return id===GATT.input?input:output;}};}};},
    disconnect(){this.connected=false;disconnected=true;}
  }};
  const link=await openBleLink(device,{cleanupMs:10});await link.close();assert.equal(disconnected,true);
});
test("USB descriptor product is mandatory even if protocol identity matches",()=>{
  assert.throws(()=>validateIdentity(info,{kind:"usb",descriptorSerial:"rynk:abc",descriptorProduct:""}),/disagree/);
});

test("bounded handshake wait rejects and tears down late completion",async()=>{
  let settle,late=false;
  const work=bounded(()=>new Promise(resolve=>{settle=resolve;}),{ms:10,label:"Handshake",late:()=>{late=true;}});
  await assert.rejects(work,/Handshake timed out/);
  settle();await tick();assert.equal(late,true);
});

test("abandonment fences retries while clean close does not",async()=>{
  let settle,reloadRequired=false;
  const pending=bounded(()=>new Promise(resolve=>{settle=resolve;}),{ms:10,onAbandon:()=>{reloadRequired=true;}});
  await assert.rejects(pending,/timed out/);assert.equal(reloadRequired,true);settle();
  reloadRequired=false;
  await bounded(async()=>42,{ms:10,onAbandon:()=>{reloadRequired=true;}});
  assert.equal(reloadRequired,false);
});
