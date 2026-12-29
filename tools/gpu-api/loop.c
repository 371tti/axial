#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <stdint.h>
#include <time.h>

typedef int64_t ns;
static const ns second = 1000000000;
struct sample {
    ns start_late, submit_cpu, submit_wall, wait_cpu, elapsed, gpu;
};

static ns now(clockid_t clock)
{
    struct timespec stamp;
    clock_gettime(clock, &stamp);
    return stamp.tv_sec * second + stamp.tv_nsec;
}

static int sleep_until(ns at)
{
    struct timespec target = {at / second, at % second};
    int error;
    do error = clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &target, NULL);
    while (error == EINTR);
    return error;
}

// Exactly one job at a time, including the last one before updates stop.
// GPU query readback is performed only during the separate profiling runs.
ns measure(int (*submit)(int, int), int (*wait_done)(void), ns (*gpu_ns)(void),
           int strip, int hz, int count, struct sample *frames)
{
    const int warmup = 4;
    ns epoch = now(CLOCK_MONOTONIC), cpu = 0;
    for (int i = 0; i < warmup + count; ++i) {
        ns at = epoch + second * i / hz;
        if (i && sleep_until(at)) return -1;
        if (i == warmup) cpu = now(CLOCK_PROCESS_CPUTIME_ID);
        struct sample scratch, *frame = i < warmup ? &scratch : &frames[i - warmup];
        ns started = now(CLOCK_MONOTONIC);
        frame->start_late = started - at;
        ns thread = now(CLOCK_THREAD_CPUTIME_ID);
        if (submit((i + 1) % 2, strip)) return -1;
        frame->submit_cpu = now(CLOCK_THREAD_CPUTIME_ID) - thread;
        frame->submit_wall = now(CLOCK_MONOTONIC) - started;
        thread = now(CLOCK_THREAD_CPUTIME_ID);
        if (wait_done()) return -1;
        frame->wait_cpu = now(CLOCK_THREAD_CPUTIME_ID) - thread;
        frame->elapsed = now(CLOCK_MONOTONIC) - started;
        frame->gpu = gpu_ns ? gpu_ns() : 0;
        if (gpu_ns && frame->gpu <= 0) return -1;
    }
    return now(CLOCK_PROCESS_CPUTIME_ID) - cpu;
}

// Clock and pacing cost, measured without touching a GPU.
int no_submit(int which, int strip) { (void)which; (void)strip; return 0; }
int no_wait(void) { return 0; }
