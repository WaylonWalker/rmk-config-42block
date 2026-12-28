#!/usr/bin/env python3
"""Package a linked nRF52840 binary into Adafruit UF2 blocks.
Never include pages before the MBR or at/after the configured storage partition.
"""
import struct
import sys
from pathlib import Path
START=0x1000
END=0xA0000
FAMILY=0xADA52840
CHUNK=256

def encode(data):
    if not data or len(data)>END-START:
        raise ValueError("Empty or oversized firmware; would overlap storage")
    n=(len(data)+CHUNK-1)//CHUNK
    for i in range(n):
        payload=data[i*CHUNK:(i+1)*CHUNK].ljust(CHUNK,b'\0')
        addr=START+i*CHUNK
        assert addr+CHUNK<=END
        yield struct.pack("<8I",0x0A324655,0x9E5D5157,0x2000,addr,CHUNK,i,n,FAMILY)+payload+bytes(476-CHUNK)+struct.pack("<I",0x0AB16F30)

if __name__=="__main__":
    src,dst=map(Path,sys.argv[1:])
    data=src.read_bytes()
    # nRF Cortex-M vector table: vector 0 points into SRAM, reset vector into flash.
    if len(data)<8: raise SystemExit("Not an ARM application image")
    sp,reset=struct.unpack_from("<II",data)
    if not (0x20000000 <= sp <= 0x20040000 and reset & 1 and START <= (reset&~1)<END):
        raise SystemExit("Unexpected nRF52840 vector table; refusing to create UF2")
    dst.write_bytes(b''.join(encode(data)))
    print(f"{dst}: {len(data)} bytes application, {dst.stat().st_size} bytes UF2")
