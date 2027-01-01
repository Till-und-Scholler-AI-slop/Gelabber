// Text that one face cannot draw, or that is written from right to left: a line cut into runs of one
// face, one script and one direction, in the order they stand on the screen. The renderer
// (text_linux.c) and the measurer (wgpu_linux.c) cut a line alike, so a drawn line is as wide as it was
// measured. Include it after ui_ime.h.
#pragma once
#include <stdlib.h>
#include <string.h>
#include <fontconfig/fontconfig.h>
#include <ft2build.h>
#include FT_FREETYPE_H
#include FT_TRUETYPE_TABLES_H
#include <hb.h>
#include <hb-ft.h>
#include "hb_linux.h"

#define UI_RUN_CAP      512u
// Faces that a character is found in beside the face it was set in: 0 is that face, 1 the fallback
// face of the host, 2 its coloured emoji, and 3 + i the i-th face that Fontconfig was asked for.
#define UI_FOUND_CAP    64u
#define UI_FACE_OWN     0u
#define UI_FACE_HOST    1u
#define UI_FACE_EMOJI   2u
#define UI_FACE_FOUND   3u

// The order in which Fontconfig offers sans-serif faces at one weight, and those taken from it.
typedef struct {
    FcFontSet *offered[2];
    bool       asked[2];
    FcPattern *found[UI_FOUND_CAP];
    uint32_t   found_count;
} UiFoundFaces;

typedef struct {
    uint32_t    off, len;
    uint32_t    face;
    hb_script_t script;
    // Odd from right to left.
    uint8_t     level;
} UiTextRun;

static inline void ui_found_free(UiFoundFaces *ff) {
    for (int b = 0; b < 2; b++) if (ff->offered[b]) FcFontSetDestroy(ff->offered[b]);
    memset(ff, 0, sizeof(*ff));
}

// The face for 'cp': the first in Fontconfig's order that has it, or UI_FACE_OWN when none has. The
// same character gets the same face whatever was asked before.
static inline uint32_t ui_found_face(UiFoundFaces *ff, uint32_t cp, bool bold) {
    int b = bold ? 1 : 0;
    if (!ff->asked[b]) {
        ff->asked[b] = true;
        FcPattern *pat = FcPatternCreate();
        if (!pat) return UI_FACE_OWN;
        FcPatternAddString(pat, FC_FAMILY, (const FcChar8 *)"sans-serif");
        FcPatternAddInteger(pat, FC_WEIGHT, bold ? FC_WEIGHT_BOLD : FC_WEIGHT_REGULAR);
        FcPatternAddBool(pat, FC_SCALABLE, FcTrue);
        FcConfigSubstitute(NULL, pat, FcMatchPattern);
        FcDefaultSubstitute(pat);
        FcResult res = FcResultNoMatch;
        ff->offered[b] = FcFontSort(NULL, pat, FcFalse, NULL, &res);
        FcPatternDestroy(pat);
    }
    const FcFontSet *set = ff->offered[b];
    for (int i = 0; set && i < set->nfont; i++) {
        FcPattern *p = set->fonts[i];
        FcCharSet *has = NULL;
        FcBool yes = FcFalse;
        FcChar8 *file = NULL;
        if (FcPatternGetCharSet(p, FC_CHARSET, 0, &has) != FcResultMatch || !FcCharSetHasChar(has, cp)) continue;
        // The atlas has one colour, and a variable face stands in the list once more for each of its weights.
        if (FcPatternGetBool(p, FC_COLOR, 0, &yes) == FcResultMatch && yes) continue;
        if (FcPatternGetBool(p, FC_VARIABLE, 0, &yes) == FcResultMatch && yes) continue;
        if (FcPatternGetBool(p, FC_SCALABLE, 0, &yes) == FcResultMatch && !yes) continue;
        if (FcPatternGetString(p, FC_FILE, 0, &file) != FcResultMatch || !file) continue;
        for (uint32_t k = 0; k < ff->found_count; k++) if (ff->found[k] == p) return UI_FACE_FOUND + k;
        if (ff->found_count == UI_FOUND_CAP) return UI_FACE_OWN;
        ff->found[ff->found_count++] = p;
        return UI_FACE_FOUND + ff->found_count - 1u;
    }
    return UI_FACE_OWN;
}

// The file and index of a face from ui_found_face.
static inline const char *ui_found_file(const UiFoundFaces *ff, uint32_t face, int *index) {
    if (face < UI_FACE_FOUND || face - UI_FACE_FOUND >= ff->found_count) return NULL;
    FcPattern *p = ff->found[face - UI_FACE_FOUND];
    FcChar8 *file = NULL;
    if (FcPatternGetString(p, FC_FILE, 0, &file) != FcResultMatch) return NULL;
    if (FcPatternGetInteger(p, FC_INDEX, 0, index) != FcResultMatch) *index = 0;
    return (const char *)file;
}

static inline bool ui_face_bold(FT_Face ft) {
    const TT_OS2 *os2 = (const TT_OS2 *)FT_Get_Sfnt_Table(ft, FT_SFNT_OS2);
    return os2 && os2->version != 0xFFFFu ? os2->usWeightClass >= 600 : (ft->style_flags & FT_STYLE_FLAG_BOLD) != 0;
}

static inline bool ui_run_joins(uint32_t cp, hb_unicode_general_category_t cat) {
    return cat == HB_UNICODE_GENERAL_CATEGORY_NON_SPACING_MARK || cat == HB_UNICODE_GENERAL_CATEGORY_SPACING_MARK ||
           cat == HB_UNICODE_GENERAL_CATEGORY_ENCLOSING_MARK || cat == HB_UNICODE_GENERAL_CATEGORY_FORMAT ||
           (cp >= 0xFE00u && cp <= 0xFE0Fu);
}

static inline bool ui_run_strong(hb_script_t s) {
    return s != HB_SCRIPT_COMMON && s != HB_SCRIPT_INHERITED && s != HB_SCRIPT_UNKNOWN;
}

// Whether a line holds a script that is written from right to left.
static inline bool ui_text_turns(const uint8_t *s, uint32_t len) {
    hb_unicode_funcs_t *u = hb_unicode_funcs_get_default();
    for (uint32_t i = 0; i < len; i++) {
        // Below U+0590 nothing is.
        if (s[i] < 0xD6u) continue;
        if (hb_script_get_horizontal_direction(hb_unicode_script(u, ui_utf8_scalar_at(s, len, i))) == HB_DIRECTION_RTL) return true;
    }
    return false;
}

static inline uint32_t ui_utf8_step(const uint8_t *s, uint32_t len, uint32_t i) {
    uint32_t j = i + 1u;
    while (j < len && (s[j] & 0xC0u) == 0x80u) j++;
    return j;
}

static inline bool ui_run_alike(const UiTextRun *a, const UiTextRun *b) {
    return a->face == b->face && a->script == b->script && a->level == b->level;
}

// Gives the signs [from, n) their level and puts runs together that no longer differ. Answers the new count.
static inline uint32_t ui_run_settle(UiTextRun *out, uint32_t from, uint32_t n, uint8_t level) {
    uint32_t kept = from;
    for (uint32_t k = from; k < n; k++) {
        out[k].level = level;
        if (kept > 0 && ui_run_alike(&out[kept - 1u], &out[k])) out[kept - 1u].len += out[k].len;
        else out[kept++] = out[k];
    }
    return kept;
}

// Cuts 's' into runs in the order of the screen and answers how many. What does not fit in 'cap' is
// left out. 'own', 'host' and 'emoji' are the face that was asked for, the host's fallback and its coloured emoji;
// the last two may be NULL.
static inline uint32_t ui_text_runs(UiFoundFaces *ff, FT_Face own, FT_Face host, FT_Face emoji, const uint8_t *s, uint32_t len, UiTextRun *out, uint32_t cap) {
    hb_unicode_funcs_t *u = hb_unicode_funcs_get_default();
    bool bold = ui_face_bold(own);
    // The first letter gives the direction of the whole line.
    uint8_t base = 0;
    hb_script_t script = HB_SCRIPT_LATIN;
    for (uint32_t i = 0; i < len; i = ui_utf8_step(s, len, i)) {
        hb_script_t sc = hb_unicode_script(u, ui_utf8_scalar_at(s, len, i));
        if (!ui_run_strong(sc)) continue;
        script = sc;
        base = hb_script_get_horizontal_direction(sc) == HB_DIRECTION_RTL ? 1 : 0;
        break;
    }
    // The rules of UAX #9 for text without explicit marks: a number stands from left to right inside
    // text from right to left, and signs between two pieces of one direction take that direction.
    uint32_t n = 0, last_face = UI_FACE_OWN;
    bool after_rtl = base == 1;
    // Runs from here on are signs whose direction the next letter decides.
    uint32_t open = 0;
    uint8_t left = base;
    for (uint32_t i = 0; i < len;) {
        uint32_t cp = ui_utf8_scalar_at(s, len, i), end = ui_utf8_step(s, len, i);
        while (end < len) {
            uint32_t next = ui_utf8_scalar_at(s, len, end);
            if (!ui_run_joins(next, hb_unicode_general_category(u, next))) break;
            end = ui_utf8_step(s, len, end);
        }
        uint32_t shown = emoji ? ui_emoji_span_end(s, len, i, FT_Get_Char_Index(own, cp) == 0) : i;
        bool is_emoji = shown > i && FT_Get_Char_Index(emoji, cp) != 0;
        if (is_emoji) end = shown;
        uint32_t want[3] = { UI_FACE_OWN, last_face, UI_FACE_HOST }, face = UI_FACE_OWN;
        bool drawn = false;
        for (uint32_t w = 0; w < 3u && !drawn && !is_emoji; w++) {
            if (want[w] >= UI_FACE_FOUND) {
                FcCharSet *has = NULL;
                drawn = FcPatternGetCharSet(ff->found[want[w] - UI_FACE_FOUND], FC_CHARSET, 0, &has) == FcResultMatch && FcCharSetHasChar(has, cp);
            } else {
                FT_Face ft = want[w] == UI_FACE_OWN ? own : host;
                drawn = ft && FT_Get_Char_Index(ft, cp) != 0;
            }
            if (drawn) face = want[w];
        }
        if (is_emoji) face = UI_FACE_EMOJI;
        else if (!drawn) face = ui_found_face(ff, cp, bold);
        if (!is_emoji) last_face = face;

        hb_script_t sc = hb_unicode_script(u, cp);
        hb_unicode_general_category_t cat = hb_unicode_general_category(u, cp);
        bool strong = ui_run_strong(sc) && cat != HB_UNICODE_GENERAL_CATEGORY_DECIMAL_NUMBER;
        bool number = cat == HB_UNICODE_GENERAL_CATEGORY_DECIMAL_NUMBER;
        if (ui_run_strong(sc)) script = sc;
        // 20:30 and 1,5 are one number.
        bool inside = (cp == ':' || cp == '.' || cp == ',' || cp == '/') && n > 0 && out[n - 1u].level == 2 && end < len && s[end] >= '0' && s[end] <= '9' &&
                      out[n - 1u].off + out[n - 1u].len == i && s[i - 1u] >= '0' && s[i - 1u] <= '9';
        uint8_t level = base;
        if (strong) {
            after_rtl = hb_script_get_horizontal_direction(sc) == HB_DIRECTION_RTL;
            level = after_rtl ? 1 : (base ? 2 : 0);
        } else if (number || inside) {
            level = after_rtl || base ? 2 : 0;
        }
        bool neutral = !strong && !number && !inside;
        if (!neutral) {
            // Beside a sign, a number counts as the text before it.
            uint8_t right = (number || inside) && after_rtl ? 1 : level;
            n = ui_run_settle(out, open, n, left == right ? left : base);
            left = right;
        }
        UiTextRun next = { .off = i, .len = end - i, .face = face, .script = script, .level = level };
        if (n > 0 && (!neutral || open < n) && ui_run_alike(&out[n - 1u], &next)) {
            out[n - 1u].len += next.len;
        } else {
            if (n == cap) break;
            out[n++] = next;
        }
        if (!neutral) open = n;
        i = end;
    }
    n = ui_run_settle(out, open, n, base);
    for (uint8_t level = 2; level > 0; level--) {
        for (uint32_t i = 0; i < n;) {
            if (out[i].level < level) { i++; continue; }
            uint32_t j = i;
            while (j < n && out[j].level >= level) j++;
            for (uint32_t a = i, z = j - 1u; a < z; a++, z--) {
                UiTextRun t = out[a];
                out[a] = out[z];
                out[z] = t;
            }
            i = j;
        }
    }
    return n;
}

// Shapes one run of 's' into 'buf'; clusters count from the start of 's'.
static inline void ui_run_shape(hb_buffer_t *buf, hb_font_t *font, const uint8_t *s, uint32_t len, const UiTextRun *run) {
    hb_buffer_clear_contents(buf);
    hb_buffer_add_utf8(buf, (const char *)s, (int)len, run->off, (int)run->len);
    hb_buffer_set_direction(buf, run->level & 1u ? HB_DIRECTION_RTL : HB_DIRECTION_LTR);
    hb_buffer_set_script(buf, run->script);
    hb_buffer_set_language(buf, hb_language_get_default());
    hb_shape(font, buf, NULL, 0);
}

// Whether a shaped line needs ui_text_runs: it is written from right to left, or has a sign that neither
// its own face nor the host's draws and that is no emoji.
static inline bool ui_line_needs_runs(hb_buffer_t *buf, FT_Face host, bool has_emoji, const uint8_t *s, uint32_t len) {
    if (ui_text_turns(s, len)) return true;
    unsigned int count = 0;
    const hb_glyph_info_t *info = hb_buffer_get_glyph_infos(buf, &count);
    for (unsigned int i = 0; i < count; i++) {
        if (info[i].codepoint != 0u) continue;
        uint32_t at = info[i].cluster, cp = ui_utf8_scalar_at(s, len, at);
        if (cp < 0x20u || ui_is_emoji_ignorable(cp) || (host && FT_Get_Char_Index(host, cp) != 0)) continue;
        if (has_emoji && ui_emoji_span_end(s, len, at, true) > at) continue;
        return true;
    }
    return false;
}

// Whether a glyph of a run takes no room: a control character, or a joiner that the face lacks.
static inline bool ui_run_blank(const hb_glyph_info_t *g, const uint8_t *s, uint32_t len) {
    uint32_t cp = ui_utf8_scalar_at(s, len, g->cluster);
    return cp < 0x20u || (g->codepoint == 0u && ui_is_emoji_ignorable(cp));
}
