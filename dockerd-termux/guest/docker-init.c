#include <time.h>
/* docker-init -- a minimal tini for the guest rootfs.
 *
 * dockerd looks for `docker-init` in PATH when a container needs a PID-1
 * reaper. Run 28: the binary was missing, dockerd warned on every API call
 * and spent ~60 s in DNS setup before starting the shim, past the prove
 * script's 60 s kill. Ship a real one: reap zombies, forward signals.
 *
 * C, not Rust: CI's toolchain step has clang/lld but no rustc (run 29). */
#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

static pid_t child_pid = -1;
static volatile sig_atomic_t pending_sig = 0;

static void on_signal(int sig) { pending_sig = sig; }

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "docker-init: usage: docker-init <command> [args...]\n");
        return 2;
    }
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = on_signal;
    sigemptyset(&sa.sa_mask);
    sa.sa_flags = 0; /* no SA_RESTART: waitpid must return EINTR */
    static const int fwd[] = {SIGHUP, SIGINT, SIGQUIT, SIGABRT, SIGUSR1, SIGTERM};
    for (size_t i = 0; i < sizeof(fwd) / sizeof(fwd[0]); i++)
        sigaction(fwd[i], &sa, NULL);
    sigaction(SIGCHLD, &sa, NULL);

    pid_t pid = fork();
    if (pid < 0) { perror("docker-init: fork"); return 127; }
    if (pid == 0) {
        execvp(argv[1], &argv[1]);
        fprintf(stderr, "docker-init: cannot run %s: %s\n", argv[1], strerror(errno));
        _exit(127);
    }
    child_pid = pid;

    int status = 1;
    int have_status = 0;
    for (;;) {
        if (pending_sig) {
            int sig = (int)pending_sig;
            pending_sig = 0;
            if (sig != SIGCHLD && child_pid > 0)
                kill(child_pid, sig);
        }
        int st;
        pid_t w = waitpid(-1, &st, WNOHANG);
        if (w > 0) {
            if (w == child_pid && !have_status) {
                have_status = 1;
                status = WIFEXITED(st) ? WEXITSTATUS(st)
                         : WIFSIGNALED(st) ? 128 + WTERMSIG(st) : 1;
            }
            continue; /* reap the next zombie, if any */
        }
        if (w < 0 && errno == ECHILD) break; /* no children left */
        if (have_status) {
            /* main child done; brief drain for reparented zombies */
            struct timespec ts = {0, 20 * 1000 * 1000};
            nanosleep(&ts, NULL);
            int st2;
            if (waitpid(-1, &st2, WNOHANG) < 0 && errno == ECHILD) break;
            continue;
        }
        struct timespec ts = {0, 10 * 1000 * 1000};
        nanosleep(&ts, NULL);
    }
    return have_status ? status : 1;
}
