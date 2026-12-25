// What the window needs from the system beyond `pkg/ui`. Every function is called on the thread of the
// window. News waits in a queue; each piece rings the bell, a socket that the window's loop watches.
#pragma once
#include <stddef.h>
#include <stdint.h>

enum {
    GAB_NEWS_NONE = 0,
    GAB_NEWS_TRAY = 1,   // the number of the item that was picked, or -1 for the icon itself
    GAB_NEWS_LINK = 2,   // an address
    GAB_NEWS_DROP = 3,   // "x\ty\n", then one path per line
    GAB_NEWS_REOPEN = 4, // the person wants to see the window
    GAB_NEWS_KEY = 5,    // "1\tACT" when it goes down, "0\tACT" when it comes up
    GAB_NEWS_TRAY_GONE = 6,
    GAB_NEWS_TRAY_HERE = 7,
    GAB_NEWS_NOTICES = 8, // whether notices can be shown: "0" there is no service, "1" yes, "2" the person is not asked yet, "3" they said no
    GAB_NEWS_NOTICE = 9,  // the address of the notice that was pressed
    GAB_NEWS_MEDIA = 10,  // a key of the media controls: "mute" or "leave"
    GAB_NEWS_UNOPENED = 12, // the path or address that `gab_desk_open` took, and no program did
    GAB_NEWS_PRESS = 11,  // a key of our window, see gab_desk_listen: "DOWN\tMODS\tCODE\tSIGN"
};

// Everything that the program writes to stderr goes to the end of this file from now on, a crash too.
uint32_t gab_desk_log(const uint8_t *path, size_t len);

// The number of the user, where the system has one.
uint32_t gab_desk_user(void);

// 1 when the locale of the person on Windows is a German one, of any country. The other systems answer 0.
uint32_t gab_desk_german(void);

// This start of the program lets the copy that runs already come to the front.
void gab_desk_give_way(void);

// Starting with the system on Windows, where that is a line in the registry. 0: no, 1: yes, 2: the person
// turned it off in the system. An empty line takes it out; answers 1 when the system took it.
uint32_t gab_desk_starts(void);
uint32_t gab_desk_start_with(const uint8_t *line, size_t len);

// Opens a file in the program that the system has for it; 1 when there is one.
uint32_t gab_desk_open(const uint8_t *path, size_t len);
// Starts a program with this command line and does not wait for it. The system may ask for rights.
uint32_t gab_desk_run(const uint8_t *path, size_t path_len, const uint8_t *line, size_t line_len);
// Says something before there is a window, and waits until it is read.
void gab_desk_alert(const uint8_t *title, size_t title_len, const uint8_t *text, size_t text_len);
// 1: the window can leave the screen and come back.
uint32_t gab_desk_can_hide(void);
// Drawing without the graphics card: whether that is possible, and the wish for it, before there is a window.
uint32_t gab_desk_can_draw_alone(void);
void gab_desk_draw_alone(void);

// `bell` is a socket to write one byte to. `id` names the program's entry in the launcher of a Linux desktop.
void gab_desk_begin(int32_t bell, const uint8_t *id, size_t id_len);
void gab_desk_attach(uint64_t host);
// The oldest news: its kind, with the text in `out`. A text that does not fit is dropped whole.
uint32_t gab_desk_take(uint8_t *out, size_t cap, uint64_t *len);

// `rgba` is the icon, `size` pixels on each side; `items` holds a line per item: "FLAGS LABEL", where
// FLAGS is a digit of 1 (can be picked), 2 (is on) and 4 (heading). Answers 0 when there is no tray.
uint32_t gab_desk_tray(const uint8_t *rgba, size_t rgba_len, uint32_t size, const uint8_t *tip, size_t tip_len, const uint8_t *items, size_t items_len);
void gab_desk_badge(const uint8_t *text, size_t len);
// The icon of the running program on the dock, the taskbar and the window, as for the tray.
void gab_desk_icon(const uint8_t *rgba, size_t rgba_len, uint32_t size);
void gab_desk_flash(void);
// How many milliseconds nobody has touched the computer. 0 when the system does not say.
uint32_t gab_desk_rests(uint64_t *ms);
void gab_desk_raise(void);
// The shape of the pointer, `UI_CURSOR_*`, where the toolkit cannot set it.
// `GAB_NO_POINTER` hides it, until it moves where the system or the toolkit brings it back.
#define GAB_NO_POINTER 99
void gab_desk_point(uint32_t kind);
// Whether the window fills the screen: 0 when nobody can tell, 1 no, 2 yes.
uint32_t gab_desk_full(void);
// Keeps the screen from going dark or locking while `on`, and says why where the system shows that. 0 when it refuses.
uint32_t gab_desk_light(uint32_t on, const uint8_t *reason, size_t len);

// Left, top, width, height in points from the top left of the first screen, and 1 when the window is
// maximised. Answers how many numbers it wrote.
uint32_t gab_desk_place(float *out, size_t n);
void gab_desk_move(float x, float y, float w, float h, uint32_t maximised);
// The usable part of every screen, four numbers each.
uint32_t gab_desk_screens(float *out, size_t n);

// A password store that never asks the person. 1: done, 0: nothing there, -1: no.
int32_t gab_desk_secret_get(const uint8_t *name, size_t name_len, uint8_t *out, size_t cap, uint64_t *len);
int32_t gab_desk_secret_set(const uint8_t *name, size_t name_len, const uint8_t *secret, size_t secret_len);

// Keys that work while another program is in front: a line per key, "ACT\tMODS\tCODE" with MODS of 1 (Ctrl),
// 2 (Shift), 4 (Alt), 8 (Meta) and 16 (whatever else is held), and CODE as the system numbers its keys (`keys.blood`). Answers a digit
// per line in `out`: 1 works, 2 taken, 3 not possible.
uint32_t gab_desk_keys(const uint8_t *lines, size_t len, uint8_t *out, size_t cap);
// While `on`, every key of our window is news: DOWN is 1 or 0, MODS as above with 16 for Alt Gr, CODE as above,
// and SIGN is what stands on the key. A key that repeats is told once.
void gab_desk_listen(uint32_t on);

// Shows a notice of the system. Five lines: its name, the address behind it, "1" when it shall make no sound,
// its title and its text. One with the same name takes the place of the one before. `rgba` is the picture
// beside it, `size` wide and high, or nothing with `size` 0.
void gab_desk_notice(const uint8_t *lines, size_t len, const uint8_t *rgba, size_t rgba_len, uint32_t size);
// Takes the notice with this name away, and all of them without a name.
void gab_desk_unnotice(const uint8_t *name, size_t len);
// Lets the system ask the person; the answer is news.
void gab_desk_ask_notices(void);

// Names the call in the media controls of the system and takes their keys. Three lines: its name, its place, and
// "1" when we are muted. Without a text there is no call any more.
void gab_desk_call(const uint8_t *lines, size_t len);

// Draws one emoji `size` pixels high and wide into `out`, RGBA with straight alpha. 0 when it has no picture, or when
// `pkg/ui` draws emoji on this system itself.
uint32_t gab_desk_emoji(const uint8_t *text, size_t len, uint32_t size, uint8_t *out, size_t cap);
// Whether the emoji font of the system has one picture for this emoji. A joined one that it lacks falls apart.
uint32_t gab_desk_draws(const uint8_t *text, size_t len);
