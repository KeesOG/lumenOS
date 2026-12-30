/* Lumen app SDK: the C ABI (D49 (4)). Implemented by sdk/lumenc (liblumenc.a). Every SDK is built on this.
 * Rules: pass the lumen_app from lumen_connect (NULL is refused); 0 / a node id on success, -1 / 0 on failure;
 * strings are pointer + length, UTF-8, no NUL needed; only the app itself is freed (lumen_free).
 * Units are 1/160 inch. Colours are 0xRRGGBBAA. The system lays out, animates and hit-tests: the app sends only
 * what changed and commits. */
#ifndef LUMEN_LUMEN_H
#define LUMEN_LUMEN_H

#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct lumen_app lumen_app;

/* Axis, cross, main and size kinds: the codes of crates/proto/appproto/schema/app.schema. */
enum { LUMEN_COLUMN = 0, LUMEN_ROW = 1, LUMEN_STACK = 2 };
enum { LUMEN_START = 0, LUMEN_CENTER = 1, LUMEN_END = 2, LUMEN_STRETCH = 3, LUMEN_BETWEEN = 3 };
enum { LUMEN_AUTO = 0, LUMEN_FIXED = 1, LUMEN_GROW = 2 };

typedef struct lumen_layout {
    uint8_t axis, cross, main, width_kind, height_kind, scroll;
    float width, height;
    float padding[4]; /* left, top, right, bottom */
    float spacing;
} lumen_layout;

enum {
    LUMEN_EVENT_TAPPED = 1,
    LUMEN_EVENT_CLOSE = 2,
    LUMEN_EVENT_GRANTED = 3,
    LUMEN_EVENT_DENIED = 4,
    LUMEN_EVENT_SURFACE = 5, /* tag: the node whose surface buffers arrived */
    LUMEN_EVENT_FRAME = 6,   /* tag: the node whose last frame is on screen: draw the next */
    LUMEN_EVENT_HIDDEN = 7,  /* out of sight: save now; frozen a few seconds later, and may be ended there */
    LUMEN_EVENT_SHOWN = 8,   /* in sight again, as it left off */
    LUMEN_EVENT_TICK = 9,    /* the time of lumen_set_tick has passed */
    LUMEN_EVENT_ALARMS = 10, /* the owner said whether the app's alarms ring: tag 1 or 0 */
    LUMEN_EVENT_ZONE = 11,   /* the owner's clock changed zone: lumen_zone has it */
    LUMEN_EVENT_TYPED = 12,  /* tag: the field whose text lumen_typed has */
    LUMEN_EVENT_ENTERED = 13, /* the same, and Enter was tapped */
    LUMEN_EVENT_KEY = 14,    /* a key of the keyboard lumen_keys asked for: tag is a LUMEN_KEY_* */
    LUMEN_EVENT_SECRET = 15  /* the owner gave the PIN (tag: the ask's number): lumen_seal and lumen_open work */
};
enum {
    LUMEN_KEY_TEXT = 0,  /* lumen_typed has what was typed or pasted */
    LUMEN_KEY_BACK = 1,  /* the letter before the cursor goes */
    LUMEN_KEY_ENTER = 2,
    LUMEN_KEY_AWAY = 3   /* the owner put the keyboard away */
};
typedef struct lumen_event {
    uint32_t kind;
    uint32_t tag; /* the tap's tag; Granted/Denied: the ask's number; Surface/Frame: the node */
    int32_t fd;   /* Granted: the file, open for reading, now the app's to close; else -1 */
} lumen_event;

enum { LUMEN_ASK_FILE = 1, LUMEN_ASK_SECRET = 2 };

lumen_app *lumen_connect(const char *name, size_t len);
void lumen_free(lumen_app *a);
float lumen_width(lumen_app *a);
float lumen_height(lumen_app *a);
uint32_t lumen_node(lumen_app *a, uint32_t parent);
uint32_t lumen_node_at(lumen_app *a, uint32_t parent, uint32_t index); /* at that child position */
/* To another place among its siblings, counted without it: the system moves it there. */
int lumen_move(lumen_app *a, uint32_t id, uint32_t index);
int lumen_remove(lumen_app *a, uint32_t id);
/* The node is the app's thing `thing` (a number of its own; 0: none). Of two nodes with the same one, the bigger opens
 * out of the smaller when it comes and closes into it when it goes: a row and the page it opens. Keep the row's list
 * under the page at opacity 0 (lumen_set_look): it takes no touch there, and is where it was when the page closes. */
int lumen_set_morph(lumen_app *a, uint32_t id, uint64_t thing);
/* When a screen changes, what leaves flows into what comes by itself: a card into a card like it, words into words; the same
 * `thing` on two says which into which. On: the node and what it holds do not, they come and go where they are. */
int lumen_set_apart(lumen_app *a, uint32_t id, bool on);
/* Fingers beyond a tap, as TAPPED events: `held` once when a finger has rested on the node (a long press; no tap follows),
 * `pulled` when the node was dragged down and let go (a sheet; the system moves it meanwhile). 0: neither. */
int lumen_set_reach(lumen_app *a, uint32_t id, uint32_t held, uint32_t pulled);
/* The node goes where the thing `thing` is on the screen, inside its parent: a menu over the row it is about. 0: not. */
int lumen_set_near(lumen_app *a, uint32_t id, uint64_t thing);
/* The node follows the scrolling node beside it: over the first `by` units of scrolling it moves by (dx, dy) and scales
 * to `scale` from its left edge; its opacity goes from `from` to `to` between `fade` and `by` units. NULL: it does not. */
typedef struct {
    float by, dx, dy, scale, fade, from, to;
} lumen_fold;
int lumen_set_fold(lumen_app *a, uint32_t id, const lumen_fold *f);
/* The node is the page's own title: the window shows none above the page while there is one. */
int lumen_set_title(lumen_app *a, uint32_t id, bool on);

/* A text field: the system draws the node's text, cursor and keyboard and says what the text became
 * (LUMEN_EVENT_TYPED, then lumen_typed). It looks as the node's label (whose words are not shown), fill and layout say.
 * Set it again only to change it yourself. `focus` going from 0 to 1 opens the keyboard on it, back to 0 puts it away. */
enum {
    LUMEN_ENTER_DONE = 0, LUMEN_ENTER_NEXT = 1, LUMEN_ENTER_SEARCH = 2,
    LUMEN_ENTER_SEND = 3, LUMEN_ENTER_GO = 4, LUMEN_ENTER_ADD = 5
};
typedef struct {
    const char *text;
    size_t text_len;
    const char *hint; /* shown faint while there is no text */
    size_t hint_len;
    uint32_t limit;   /* most bytes of text (0: 16384, the most there is) */
    uint8_t many;     /* more lines than one: Enter begins a new one */
    uint8_t enter;    /* the word on Enter */
    uint8_t focus;
    uint8_t secret;   /* drawn as dots, not to be copied */
    uint8_t digits;   /* the keyboard opens on its numbers */
} lumen_field;
int lumen_set_field(lumen_app *a, uint32_t id, const lumen_field *f);
int64_t lumen_typed(lumen_app *a, char *buf, size_t cap); /* the last typing event's text: length */
/* The keyboard for an app that draws its own text: each key is a LUMEN_EVENT_KEY. */
int lumen_keys(lumen_app *a, bool on, uint8_t enter);
int lumen_set_layout(lumen_app *a, uint32_t id, const lumen_layout *l);
int lumen_set_fill(lumen_app *a, uint32_t id, uint32_t color, float radius, float elevation);
int lumen_set_label(lumen_app *a, uint32_t id, const char *text, size_t len, float size, uint32_t color,
                    uint8_t align, uint8_t weight);
int lumen_set_tap(lumen_app *a, uint32_t id, uint32_t tag);
int lumen_set_look(lumen_app *a, uint32_t id, float opacity, float scale);
int lumen_commit(lumen_app *a);

/* The system style (D110). An app names a token; the system gives the value of the user's style and restyles
 * the node when the user changes it. The numbers are the tokens' places in crates/graphics/style (a test holds them). */
/* Colour roles. */
#define LUMEN_ROLE_BACKGROUND 0
#define LUMEN_ROLE_SURFACE 1
#define LUMEN_ROLE_SURFACE_RAISED 2
#define LUMEN_ROLE_SURFACE_SUNKEN 3
#define LUMEN_ROLE_ON_SURFACE 4
#define LUMEN_ROLE_ON_SURFACE_DIM 5
#define LUMEN_ROLE_ON_SURFACE_FAINT 6
#define LUMEN_ROLE_OUTLINE 7
#define LUMEN_ROLE_ACCENT 8
#define LUMEN_ROLE_ON_ACCENT 9
#define LUMEN_ROLE_ACCENT_SOFT 10
#define LUMEN_ROLE_ON_ACCENT_SOFT 11
#define LUMEN_ROLE_POSITIVE 12
#define LUMEN_ROLE_ON_POSITIVE 13
#define LUMEN_ROLE_WARNING 14
#define LUMEN_ROLE_ON_WARNING 15
#define LUMEN_ROLE_DANGER 16
#define LUMEN_ROLE_ON_DANGER 17
#define LUMEN_ROLE_SCRIM 18
#define LUMEN_ROLE_GLASS 19
#define LUMEN_ROLE_GLASS_STRONG 20
#define LUMEN_ROLE_ON_GLASS 21
#define LUMEN_ROLE_ON_GLASS_DIM 22
#define LUMEN_ROLE_PRESS 23
#define LUMEN_ROLE_VEIL 24
#define LUMEN_ROLE_BAR 25
/* Text styles. */
#define LUMEN_TEXT_DISPLAY 0
#define LUMEN_TEXT_TITLE 1
#define LUMEN_TEXT_HEADING 2
#define LUMEN_TEXT_SUBHEADING 3
#define LUMEN_TEXT_BODY_LARGE 4
#define LUMEN_TEXT_BODY 5
#define LUMEN_TEXT_LABEL 6
#define LUMEN_TEXT_CAPTION 7
#define LUMEN_TEXT_SMALL 8
/* Radius tokens. */
#define LUMEN_RADIUS_XS 0
#define LUMEN_RADIUS_S 1
#define LUMEN_RADIUS_M 2
#define LUMEN_RADIUS_L 3
#define LUMEN_RADIUS_XL 4
#define LUMEN_RADIUS_FULL 5
/* Elevation tokens. */
#define LUMEN_ELEVATION_NONE 0
#define LUMEN_ELEVATION_LOW 1
#define LUMEN_ELEVATION_MID 2
#define LUMEN_ELEVATION_HIGH 3
/* Spring tokens. */
#define LUMEN_SPRING_SPATIAL_FAST 0
#define LUMEN_SPRING_SPATIAL 1
#define LUMEN_SPRING_SPATIAL_SLOW 2
#define LUMEN_SPRING_EFFECTS_FAST 3
#define LUMEN_SPRING_EFFECTS 4
#define LUMEN_SPRING_EFFECTS_SLOW 5
/* In place of a token: the raw value beside it is drawn. */
#define LUMEN_RAW 255
/* Raw values and tokens mixed, per value: where a token is given, the raw value beside it is only what a system
 * that does not know the token draws. */
int lumen_set_fill_mixed(lumen_app *a, uint32_t id, uint32_t color, float radius, float elevation, uint8_t role,
                         uint8_t radius_role, uint8_t elevation_role);
int lumen_set_label_mixed(lumen_app *a, uint32_t id, const char *text, size_t len, float size, uint32_t color,
                          uint8_t align, uint8_t weight, uint8_t text_style, uint8_t role);
int lumen_set_fill_style(lumen_app *a, uint32_t id, uint8_t role, uint8_t radius, uint8_t elevation);
int lumen_set_label_style(lumen_app *a, uint32_t id, const char *text, size_t len, uint8_t text_style, uint8_t role,
                          uint8_t align);
int lumen_set_look_spring(lumen_app *a, uint32_t id, float opacity, float scale, uint8_t spring);
/* The node's state, drawn by the system the same in every app: disabled (dimmed, no taps reach it or what is under
 * it) and selected (the accent's soft card, its text in the matching ink). */
int lumen_set_state(lumen_app *a, uint32_t id, bool disabled, bool selected);
/* The app's card on the home (one per app; a later one replaces it, NULL takes it away). The system draws it under
 * the app's name and icon and counts its time; it stays when the app ends, until `until` (at most a day ahead) or
 * until the owner removes it. Times are seconds since 1970. */
enum { LUMEN_COUNT_NONE = 0, LUMEN_COUNT_DOWN = 1 /* the time left until `at` */, LUMEN_COUNT_UP = 2 /* gone since */ };
typedef struct {
    const char *title; /* at most 48 characters are shown */
    size_t title_len;
    const char *text; /* a line under it: at most 96 */
    size_t text_len;
    uint64_t until;
    uint64_t at;
    uint8_t count;
    uint8_t progress; /* percent done + 1, shown as a bar; 0: no bar */
} lumen_card;
int lumen_set_card(lumen_app *a, const lumen_card *c);
/* The system rings for the app: a full screen under its name and icon, whether the app runs or not. `id` is the app's own
 * number (a later call with it replaces the alarm). `at`: once, seconds since 1970; or 0, and it rings at `minute` of the
 * owner's day on `days` (bit 0 Monday ... bit 6 Sunday). Both 0: taken away. `quiet`: a reminder, felt once and not repeated. At most 32.
 * The first one asks the owner. */
int lumen_set_alarm(lumen_app *a, uint32_t id, const char *title, size_t len, uint64_t at, uint16_t minute, uint8_t days,
                    bool quiet);
/* Seconds the owner's clock is ahead of UTC now. */
int32_t lumen_zone(lumen_app *a);
/* A TICK event every `ms` milliseconds, as the wall clock passes a multiple of them, while the app is in sight. 0: none. */
int lumen_set_tick(lumen_app *a, uint32_t ms);
int lumen_wait(lumen_app *a, lumen_event *e);
/* Asks for something outside the app (D64): LUMEN_ASK_FILE = a file the user picks (the pick is the grant). The
 * answer comes through lumen_wait as GRANTED or DENIED with tag == ask. */
int lumen_ask(lumen_app *a, uint32_t ask, uint8_t kind, const char *why, size_t len);
int64_t lumen_granted_name(lumen_app *a, char *buf, size_t cap); /* the last granted file's name: length */

/* The app's secrets (D155). lumen_ask with LUMEN_ASK_SECRET brings the system's PIN pad over the app, which never sees the
 * PIN; LUMEN_EVENT_SECRET says that the key is there. lumen_seal then makes bytes (LUMEN_SEAL_MORE more than `len`) that
 * only this app opens, only after the owner's PIN and only under the same `name`; lumen_open gives them back. Both: the
 * length, or -1. Call lumen_forget when what was opened is closed; the key is also forgotten once the app has handled
 * LUMEN_EVENT_HIDDEN. With the PIN lost they are lost too: say so before the first. */
enum { LUMEN_SEAL_MORE = 56 };
int64_t lumen_seal(lumen_app *a, const char *name, size_t name_len, const void *data, size_t len, void *out, size_t cap);
int64_t lumen_open(lumen_app *a, const char *name, size_t name_len, const void *data, size_t len, void *out, size_t cap);
void lumen_forget(lumen_app *a);

/* The app's own pixels (D65): node `id` shows what the app draws with the CPU, width x height pixels (its box
 * becomes that size; 0 x 0 stops it). After LUMEN_EVENT_SURFACE, lumen_frame gives a buffer (RGBA8 premultiplied,
 * rows top first, *stride bytes from one row to the next, the first width * 4 of them shown) or NULL when the system
 * holds both; lumen_present shows it from the next screen frame. LUMEN_EVENT_FRAME (once per screen frame) is the
 * cue to draw the next. The system's GPU reads the buffers as they are where it can (D66): lumen_frame may wait
 * until it has finished with the one it hands out. */
float lumen_unit(lumen_app *a); /* pixels per unit */
int lumen_surface(lumen_app *a, uint32_t id, uint32_t width, uint32_t height);
uint8_t *lumen_frame(lumen_app *a, uint32_t id, uint32_t *width, uint32_t *height, uint32_t *stride);
int lumen_present(lumen_app *a, uint32_t id);

/* The app's own data folder (D64; installed apps only): kept across restarts and reboots, removed at uninstall.
 * Files have plain names (no '/'), are read whole and written whole (after a crash: the old file or the new). */
int lumen_data_dir(void);                     /* its descriptor, or -1 when there is none */
int64_t lumen_data_read(const char *name, size_t name_len, void *buf, size_t cap); /* length, -1 none, -2 error */
int lumen_data_write(const char *name, size_t name_len, const void *data, size_t len); /* 0, or -1 */
int lumen_data_remove(const char *name, size_t name_len); /* 0 (also when there is none), or -1 */

#ifdef __cplusplus
}
#endif
#endif
