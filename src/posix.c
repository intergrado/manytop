// Narrow bridge for functions missing from Rattle's standard library.
// The single-threaded Rattle event loop owns every slot and supplies the argv.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/wait.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>

// Link with --wrap=main so no Rattle instructions run on pre-v3 machines.
// The startup code and the portable runtime both target baseline x86-64.
extern int __real_main(int argc, char **argv, char **envp);
extern int rf_portable_main(int argc, char **argv);

int __wrap_main(int argc, char **argv, char **envp) {
    __builtin_cpu_init();
    if (__builtin_cpu_supports("x86-64-v3")) return __real_main(argc, argv, envp);
    return rf_portable_main(argc, argv);
}

enum { SLOTS = 64, MAX_ARGS = 48 };
struct child { pid_t pid; int fd[2]; int requests; };
static struct child children[SLOTS];
static struct termios saved;
static volatile sig_atomic_t stopping, suspending;
static int in_tui;

static void on_signal(int sig) {
    if (sig == SIGTSTP) suspending = 1;
    else if (sig != SIGWINCH) stopping = 1;
}

int rf_interactive(void) {
    return isatty(STDIN_FILENO) && isatty(STDOUT_FILENO);
}

int64_t rf_clock_ticks(void) { return sysconf(_SC_CLK_TCK); }
int64_t rf_page_bytes(void) { return sysconf(_SC_PAGESIZE); }

static int enter(void) {
    if (!rf_interactive() || tcgetattr(STDIN_FILENO, &saved) != 0) return -1;
    struct termios t = saved;
    t.c_lflag &= ~(ECHO | ICANON | IEXTEN);
    t.c_iflag &= ~(IXON | ICRNL);
    t.c_cc[VMIN] = 0;
    t.c_cc[VTIME] = 0;
    if (tcsetattr(STDIN_FILENO, TCSANOW, &t) != 0) return -1;
    in_tui = 1;
    // Button events only, with decimal cell coordinates for wide screens.
    return fputs("\033[?1049h\033[?25l\033[?7l\033[?1006h\033[?1000h\033[2J", stdout) < 0 || fflush(stdout) ? -1 : 0;
}

static void leave(void) {
    if (!in_tui) return;
    in_tui = 0;
    fputs("\033[?1000l\033[?1006l\033[0m\033[?7h\033[?25h\033[?1049l", stdout);
    fflush(stdout);
    while (tcsetattr(STDIN_FILENO, TCSANOW, &saved) < 0 && errno == EINTR) {}
}

void rf_stop(size_t slot) {
    if (slot >= SLOTS || !children[slot].pid) return;
    struct child *p = &children[slot];
    // The child is group leader. No PID reuse is possible before waitpid.
    kill(-p->pid, SIGKILL);
    close(p->requests);
    for (int i = 0; i < 2; i++) if (p->fd[i] >= 0) close(p->fd[i]);
    while (waitpid(p->pid, NULL, 0) < 0 && errno == EINTR) {}
    p->pid = 0;
}

static void finish(void) {
    leave();
    for (size_t i = 0; i < SLOTS; i++) rf_stop(i);
}

int rf_setup(int interactive) {
    // Keep the collector pipes above fd 2 even if a pipeline was launched
    // with e.g. stdin closed. Own our children's exit status until waitpid.
    for (int fd = 0; fd < 3; fd++) {
        if (fcntl(fd, F_GETFD) < 0 && errno == EBADF && open("/dev/null", O_RDWR) != fd)
            return -1;
    }
    struct sigaction child = { .sa_handler = SIG_DFL };
    sigemptyset(&child.sa_mask);
    if (sigaction(SIGCHLD, &child, NULL) < 0) return -1;
    child.sa_handler = SIG_IGN;
    if (sigaction(SIGPIPE, &child, NULL) < 0) return -1;
    struct sigaction action = { .sa_handler = on_signal };
    sigemptyset(&action.sa_mask);
    const int signals[] = { SIGINT, SIGTERM, SIGHUP, SIGQUIT, SIGWINCH, SIGTSTP };
    for (size_t i = 0; i < sizeof signals / sizeof *signals; i++)
        if (sigaction(signals[i], &action, NULL) < 0) return -1;
    if (atexit(finish) != 0) return -1;
    return interactive ? enter() : 0;
}

void rf_size(int *w, int *h) {
    struct winsize size;
    if (ioctl(STDOUT_FILENO, TIOCGWINSZ, &size) == 0 && size.ws_col && size.ws_row) {
        *w = size.ws_col;
        *h = size.ws_row;
    }
}

uint64_t rf_now(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t) < 0) {
        stopping = 1;
        return 0;
    }
    return (uint64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

int rf_clock(void) {
    time_t now = time(NULL);
    struct tm t;
    if (!localtime_r(&now, &t)) return 0;
    return t.tm_hour * 10000 + t.tm_min * 100 + t.tm_sec;
}

// NUL-separated argument bytes with a final NUL. No local shell evaluation.
int rf_start(size_t slot, const char *args, size_t length) {
    if (slot >= SLOTS || children[slot].pid || !length || args[length - 1]) return EINVAL;
    char *argv[MAX_ARGS + 1];
    size_t count = 0;
    for (size_t i = 0; i < length; i += strlen(args + i) + 1) {
        if (count == MAX_ARGS) return E2BIG;
        argv[count++] = (char *)(args + i);
    }
    argv[count] = NULL;

    int pipes[2][2] = { {-1, -1}, {-1, -1} };
    posix_spawn_file_actions_t files;
    posix_spawnattr_t attr;
    int err = posix_spawn_file_actions_init(&files);
    if (err) return err;
    err = posix_spawnattr_init(&attr);
    if (err) {
        posix_spawn_file_actions_destroy(&files);
        return err;
    }
    sigset_t defaults;
    sigemptyset(&defaults);
    sigaddset(&defaults, SIGPIPE);
    err = posix_spawnattr_setsigdefault(&attr, &defaults);
    if (!err) err = posix_spawnattr_setpgroup(&attr, 0);
    if (!err) err = posix_spawnattr_setflags(&attr, POSIX_SPAWN_SETPGROUP | POSIX_SPAWN_SETSIGDEF);
    int input[2] = {-1, -1};
    if (!err && (pipe2(input, O_CLOEXEC) < 0 || fcntl(input[1], F_SETFL, O_NONBLOCK) < 0))
        err = errno;
    if (!err) err = posix_spawn_file_actions_adddup2(&files, input[0], 0);
    for (int i = 0; !err && i < 2; i++) {
        if (pipe2(pipes[i], O_CLOEXEC) < 0 || fcntl(pipes[i][0], F_SETFL, O_NONBLOCK) < 0)
            err = errno;
        else
            err = posix_spawn_file_actions_adddup2(&files, pipes[i][1], i + 1);
    }
    struct child *p = &children[slot];
    pid_t pid;
    if (!err) err = posix_spawnp(&pid, argv[0], &files, &attr, argv, environ);
    posix_spawn_file_actions_destroy(&files);
    posix_spawnattr_destroy(&attr);
    for (int i = 0; i < 2; i++) {
        if (pipes[i][1] >= 0) close(pipes[i][1]);
        if (err && pipes[i][0] >= 0) close(pipes[i][0]);
    }
    if (input[0] >= 0) close(input[0]);
    if (err && input[1] >= 0) close(input[1]);
    if (!err) *p = (struct child){ pid, { pipes[0][0], pipes[1][0] }, input[1] };
    return err;
}

// A two-byte record fits in PIPE_BUF, so the nonblocking write is atomic.
int rf_request(size_t slot, uint8_t command) {
    if (slot >= SLOTS || !children[slot].pid) return -1;
    const uint8_t request[2] = {command, '\n'};
    ssize_t n;
    do {
        n = write(children[slot].requests, request, sizeof request);
    } while (n < 0 && errno == EINTR);
    return n == 2 ? 0 : -1;
}

// Zero means "would block". A negative result ends this stream.
int rf_read(size_t slot, int which, unsigned char *buf, size_t size) {
    if (slot >= SLOTS || !children[slot].pid || which < 0 || which > 1) return -1;
    int *fd = &children[slot].fd[which];
    if (*fd < 0) return -1;
    ssize_t n = read(*fd, buf, size);
    if (n > 0) return (int)n;
    if (n < 0 && (errno == EAGAIN || errno == EINTR)) return 0;
    close(*fd);
    *fd = -1;
    return -1;
}

// Wait for either input, collector output, a timer, or a signal.
int rf_wait(int ms, unsigned char *keys, size_t size) {
    if (stopping) return -1;
    if (suspending) {
        suspending = 0;
        int resume = in_tui;
        leave();
        raise(SIGSTOP);
        if (resume && enter()) return -1;
        return -2;
    }
    struct pollfd fds[1 + SLOTS * 2] = {{ in_tui ? 0 : -1, POLLIN, 0 }};
    nfds_t n = 1;
    for (size_t i = 0; i < SLOTS; i++) {
        if (!children[i].pid) continue;
        for (int j = 0; j < 2; j++)
            fds[n++] = (struct pollfd){ children[i].fd[j], POLLIN, 0 };
    }
    if (poll(fds, n, ms) < 0 && errno != EINTR) return -1;
    if (stopping || (fds[0].revents & (POLLERR | POLLHUP | POLLNVAL))) return -1;
    if (!(fds[0].revents & POLLIN)) return 0;
    ssize_t bytes = read(0, keys, size);
    return bytes < 0 && errno == EINTR ? 0 : (int)bytes;
}
