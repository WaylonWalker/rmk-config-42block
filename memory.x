/* Adafruit nRF52 UF2 bootloader, with space reserved for RMK storage.
 * App: 0x1000..0xA0000; storage: 0xA0000..0xC0000.
 * Never target a different bootloader without verifying its flash map. */
MEMORY
{
  FLASH : ORIGIN = 0x00001000, LENGTH = 636K
  RAM : ORIGIN = 0x20000008, LENGTH = 255K
}
