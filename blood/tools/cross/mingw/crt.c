// Two names of Microsoft's C runtime that mingw-w64 spells differently or not at all.
int _fltused = 0x9875;
__asm__(".globl __chkstk\n__chkstk:\n\tjmp ___chkstk_ms\n");
