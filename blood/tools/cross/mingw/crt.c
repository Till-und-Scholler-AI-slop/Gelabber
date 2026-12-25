// Names of Microsoft's C runtime that mingw-w64 spells differently or not at all. Its headers mean the `_setjmp` of the
// old runtime, and Blood links the new one. A jump keeps the caller whose place is to be remembered.
int _fltused = 0x9875;
__asm__(".globl __chkstk\n__chkstk:\n\tjmp ___chkstk_ms\n");
__asm__(".globl _setjmp\n_setjmp:\n\tjmp __intrinsic_setjmp\n");
