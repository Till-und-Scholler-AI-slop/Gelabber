/* A thread that makes every call into one part of the system, in turn. Whoever asks waits only until
 * a deadline: a service of the system that hangs costs the answer and not the program. */
#ifndef GAB_WORKER_H
#define GAB_WORKER_H
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>

typedef struct gab_job gab_job;
struct gab_job {
    void (*run)(gab_job *);
    /* Takes back what `run` did when nobody waits any more, and frees the job. Without it the job is
     * one that has to happen in any case, like closing, and is freed with free(). */
    void (*undo)(gab_job *);
    void *object; int32_t error, system_error;
    gab_job *next; bool done; _Atomic bool alone;
};
typedef struct {
    pthread_mutex_t lock; pthread_cond_t change; bool started; gab_job *first, *last, *running; uint64_t since_ms;
} gab_worker;
#define GAB_WORKER_INIT { .lock = PTHREAD_MUTEX_INITIALIZER, .change = PTHREAD_COND_INITIALIZER }

extern _Atomic uint32_t gab_deadline_ms;
/* GAB_OK: the job is done and the caller's to free. GAB_NOT_RESPONDING: the worker keeps the job. */
int32_t gab_ask(gab_worker *w, gab_job *job);
/* Whether the worker has nothing left to do, waiting for that at most `timeout_ms`. */
bool gab_settled(gab_worker *w, uint32_t timeout_ms);
#endif
