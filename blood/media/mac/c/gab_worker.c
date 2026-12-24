#include "gab_worker.h"
#include "gab_host.h"
#include <stdlib.h>

_Atomic uint32_t gab_deadline_ms = 3000;
static uint64_t later(uint32_t ms) { return gab_now_ns() + (uint64_t)ms * 1000000; }

static void leave(gab_job *job) { if (job->undo) job->undo(job); else free(job); }
static GAB_THREAD work(void *p) {
    gab_worker *w = p; gab_mutex_take(&w->lock);
    for (;;) {
        while (!w->first) gab_await(&w->change, &w->lock, 0);
        gab_job *job = w->first; w->first = job->next; if (!w->first) w->last = NULL;
        w->running = job; w->since_ns = gab_now_ns();
        bool skip = job->undo && atomic_load(&job->alone);
        gab_mutex_give(&w->lock);
        if (!skip) job->run(job);
        gab_mutex_take(&w->lock);
        /* From here on the caller either sees `done`, or has gone before and left the job to us. */
        if (atomic_load(&job->alone)) { gab_mutex_give(&w->lock); leave(job); gab_mutex_take(&w->lock); } else job->done = true;
        w->running = NULL; gab_changed(&w->change);
    }
    return 0;
}

int32_t gab_ask(gab_worker *w, gab_job *job) {
    uint32_t most = atomic_load(&gab_deadline_ms); job->next = NULL; job->done = false; atomic_store(&job->alone, false);
    gab_mutex_take(&w->lock);
    if (!w->started) {
        w->started = gab_thread(work, w);
        if (!w->started) { gab_mutex_give(&w->lock); atomic_store(&job->alone, true); if (!job->undo) job->run(job); leave(job); return GAB_NO_MEMORY; }
    }
    /* A worker that is stuck gets no more requests: the service it waits for is ill already. */
    bool stuck = w->running && gab_now_ns() - w->since_ns > (uint64_t)most * 1000000;
    if (stuck && job->undo) { atomic_store(&job->alone, true); gab_mutex_give(&w->lock); leave(job); return GAB_NOT_RESPONDING; }
    if (w->last) w->last->next = job; else w->first = job;
    w->last = job; gab_changed(&w->change);
    uint64_t end = later(stuck ? 0 : most);
    while (!job->done && gab_now_ns() < end) gab_await(&w->change, &w->lock, end);
    bool done = job->done; if (!done) atomic_store(&job->alone, true);
    gab_mutex_give(&w->lock);
    return done ? GAB_OK : GAB_NOT_RESPONDING;
}

bool gab_settled(gab_worker *w, uint32_t timeout_ms) {
    uint64_t end = later(timeout_ms); gab_mutex_take(&w->lock);
    while ((w->first || w->running) && gab_now_ns() < end) gab_await(&w->change, &w->lock, end);
    bool ok = !w->first && !w->running; gab_mutex_give(&w->lock); return ok;
}
