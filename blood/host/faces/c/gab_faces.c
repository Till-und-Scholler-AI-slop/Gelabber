// The typeface of the window, inside the program: nothing to install beside it and nothing that can be missing.
#include <stdint.h>
#include <string.h>

// tools/faces.py makes the files. `.inc`, because Blood notices a change only in files of that kind.
static const uint8_t regular[] = {
#embed "regular.ttf.inc"
};
static const uint8_t medium[] = {
#embed "medium.ttf.inc"
};
static const uint8_t semibold[] = {
#embed "semibold.ttf.inc"
};
static const uint8_t bold[] = {
#embed "bold.ttf.inc"
};
static const uint8_t title[] = {
#embed "title.ttf.inc"
};
static const uint8_t display[] = {
#embed "display.ttf.inc"
};
static const uint8_t italic[] = {
#embed "italic.ttf.inc"
};
static const uint8_t semibold_italic[] = {
#embed "semibold-italic.ttf.inc"
};

// In the order of `host.faces.Face`.
static const struct { const uint8_t *at; uint64_t len; } faces[] = {
    { regular, sizeof regular }, { medium, sizeof medium }, { semibold, sizeof semibold }, { bold, sizeof bold },
    { title, sizeof title }, { display, sizeof display }, { italic, sizeof italic }, { semibold_italic, sizeof semibold_italic },
};

uint64_t gab_face_size(uint32_t n) { return n < sizeof faces / sizeof *faces ? faces[n].len : 0; }

// Copies the file into `out` when it fits.
bool gab_face_copy(uint32_t n, uint8_t *out, uint64_t cap) {
    if (n >= sizeof faces / sizeof *faces || cap < faces[n].len) return false;
    memcpy(out, faces[n].at, faces[n].len);
    return true;
}
