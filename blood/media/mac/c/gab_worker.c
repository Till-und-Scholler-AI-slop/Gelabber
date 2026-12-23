#include "gab_worker.h"
#include "gab_host.h"
#include <stdlib.h>
#include <time.h>

_Atomic uint32_t gab_deadline_ms = 3000;
static uint64_t now_ms(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 1000000; }
static void wait_until(gab_worker *w, uint64_t end) {
    uint64_t now = now_ms(), left = end > now ? end - now : 0; struct timespec t = { (time_t)(left / 1000), (long)(left % 1000) * 1000000 };
    pthread_cond_timedwait_relative_np(&w->change, &w->lock, &t);
}

static void leave(gab_job *job) { if (job->undo) job->undo(job); else free(job); }
static void *work(void *p) {
    gab_worker *w = p; pthread_setname_np("gab.device"); pthread_mutex_lock(&w->lock);
    for (;;) {
        while (!w->first) pthread_cond_wait(&w->change, &w->lock);
        gab_job *job = w->first; w->first = job->next; if (!w->first) w->last = NULL;
        w->running = job; w->since_ms = now_ms();
        bool skip = job->undo && atomic_load(&job->alone);
        pthread_mutex_unlock(&w->lock);
        if (!skip) job->run(job);
        pthread_mutex_lock(&w->lock);
        /* From here on the caller either sees `done`, or has gone before and left the job to us. */
        if (atomic_load(&job->alone)) { pthread_mutex_unlock(&w->lock); leave(job); pthread_mutex_lock(&w->lock); } else job->done = true;
        w->running = NULL; pthread_cond_broadcast(&w->change);
    }
    return NULL;
}

int32_t gab_ask(gab_worker *w, gab_job *job) {
    uint32_t most = atomic_load(&gab_deadline_ms); job->next = NULL; job->done = false; atomic_store(&job->alone, false);
    pthread_mutex_lock(&w->lock);
    if (!w->started) {
        pthread_t t; pthread_attr_t a; pthread_attr_init(&a); pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED); pthread_attr_set_qos_class_np(&a, QOS_CLASS_USER_INITIATED, 0);
        w->started = pthread_create(&t, &a, work, w) == 0; pthread_attr_destroy(&a);
        if (!w->started) { pthread_mutex_unlock(&w->lock); atomic_store(&job->alone, true); if (!job->undo) job->run(job); leave(job); return GAB_NO_MEMORY; }
    }
    /* A worker that is stuck gets no more requests: the service it waits for is ill already. */
    bool stuck = w->running && now_ms() - w->since_ms > most;
    if (stuck && job->undo) { atomic_store(&job->alone, true); pthread_mutex_unlock(&w->lock); leave(job); return GAB_NOT_RESPONDING; }
    if (w->last) w->last->next = job; else w->first = job;
    w->last = job; pthread_cond_broadcast(&w->change);
    uint64_t end = now_ms() + (stuck ? 0 : most);
    while (!job->done && now_ms() < end) wait_until(w, end);
    bool done = job->done; if (!done) atomic_store(&job->alone, true);
    pthread_mutex_unlock(&w->lock);
    return done ? GAB_OK : GAB_NOT_RESPONDING;
}

bool gab_settled(gab_worker *w, uint32_t timeout_ms) {
    uint64_t end = now_ms() + timeout_ms; pthread_mutex_lock(&w->lock);
    while ((w->first || w->running) && now_ms() < end) wait_until(w, end);
    bool ok = !w->first && !w->running; pthread_mutex_unlock(&w->lock); return ok;
}
