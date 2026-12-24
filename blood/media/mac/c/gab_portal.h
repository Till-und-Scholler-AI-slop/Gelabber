/* The dialog of the desktop in which a person chooses what to show, and what they chose. */
#ifndef GAB_PORTAL_H
#define GAB_PORTAL_H
#include "gab_common.h"
typedef struct gab_shared gab_shared;
/* Asks and waits for the answer: GAB_OK, GAB_DENIED when the person closed the dialog, GAB_NOT_SUPPORTED without one. */
int32_t gab_portal_ask(gab_shared **out, uint32_t *width, uint32_t *height, bool *window);
/* Takes the question back, from any thread: it answers GAB_DENIED then. */
void gab_portal_stop(void);
/* Where PipeWire has the pictures: a connection of our own to it, and the number of the stream. */
int gab_shared_fd(gab_shared *s);
uint32_t gab_shared_node(gab_shared *s);
/* The desktop has ended it. */
bool gab_shared_over(gab_shared *s);
void gab_shared_close(gab_shared *s);
#endif
