// Host code and packed arguments live in native.py for the entire worker lifetime.
#include <stdint.h>
#include <stdio.h>
#include <time.h>
#include <immintrin.h>

struct command {
    void (*launch)(void *);
    void *args;
    volatile uint64_t *start, *end;
};
static struct command commands[2][2];
static uint64_t *timeline, *put;
static int64_t *error;
static uint64_t pending;
static int sleep_wait;
static struct command active;

void bind_command(int which, int strip, void (*launch)(void *), void *args,
                  uint64_t *start, uint64_t *end)
{
    commands[which][strip] = (struct command){launch, args, start, end};
}

void bind_sync(uint64_t *signal, uint64_t *producer, int64_t *status, int sleep)
{
    timeline = signal;
    put = producer;
    error = status;
    sleep_wait = sleep;
}

int submit(int which, int strip)
{
    if (pending || (unsigned)which > 1 || (unsigned)strip > 1)
        return -1;
    active = commands[which][strip];
    uint64_t before = *put, last = timeline[1];
    active.launch(active.args);
    pending = timeline[1];
    if (*put != before + 1 || pending <= last) {
        fprintf(stderr, "Expected one GPFIFO entry and a new timeline value\n");
        return -1;
    }
    return 0;
}

int wait_done(void)
{
    if (!pending) return -1;
    struct timespec start, now;
    clock_gettime(CLOCK_MONOTONIC, &start);
    unsigned spins = 0;
    while (__atomic_load_n(timeline, __ATOMIC_ACQUIRE) < pending) {
        if (sleep_wait) {
            if (clock_nanosleep(CLOCK_MONOTONIC, 0, &(struct timespec){.tv_nsec = 50000}, NULL))
                return -1;
        } else {
            _mm_pause();
            if (++spins % 1024) continue;
        }
        clock_gettime(CLOCK_MONOTONIC, &now);
        if (__atomic_load_n(error, __ATOMIC_ACQUIRE) ||
            (now.tv_sec - start.tv_sec) * 1000000000LL + now.tv_nsec - start.tv_nsec >= 2000000000LL) {
            fprintf(stderr, "NV timeline failed or timed out\n");
            return -1;
        }
    }
    pending = 0;
    return __atomic_load_n(error, __ATOMIC_ACQUIRE) ? -1 : 0;
}

int64_t gpu_ns(void)
{
    static uint64_t last_end;
    uint64_t start = *active.start, end = *active.end;
    if (start <= last_end || end <= start) return -1;
    last_end = end;
    return end - start;
}
