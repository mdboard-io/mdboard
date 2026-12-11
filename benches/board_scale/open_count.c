/*
 * Counts open(2)/openat(2) calls made by the process and writes them, one per
 * line, to $MDBOARD_OPEN_COUNT at exit. Used by the board-scale benchmark to
 * measure how many files a command opens.
 *
 * Build: see bench.py. On macOS it is injected with DYLD_INSERT_LIBRARIES and
 * uses the DYLD interpose section; on Linux it is a normal LD_PRELOAD shim.
 */
#if defined(__APPLE__)
#define _DARWIN_C_SOURCE
#else
#define _GNU_SOURCE
#endif

#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

#if defined(__APPLE__)
#include <sys/syscall.h>
#else
#include <dlfcn.h>
#endif

static unsigned long opens = 0;
static unsigned long openats = 0;

#if defined(__APPLE__)
static int raw_open(const char *path, int flags, int mode) {
  return (int)syscall(SYS_open, path, flags, mode);
}
static int raw_openat(int dirfd, const char *path, int flags, int mode) {
  return (int)syscall(SYS_openat, dirfd, path, flags, mode);
}

int my_open(const char *path, int flags, ...) {
  mode_t mode = 0;
  if (flags & O_CREAT) {
    va_list ap;
    va_start(ap, flags);
    mode = (mode_t)va_arg(ap, int);
    va_end(ap);
  }
  opens++;
  return raw_open(path, flags, mode);
}

int my_openat(int dirfd, const char *path, int flags, ...) {
  mode_t mode = 0;
  if (flags & O_CREAT) {
    va_list ap;
    va_start(ap, flags);
    mode = (mode_t)va_arg(ap, int);
    va_end(ap);
  }
  openats++;
  return raw_openat(dirfd, path, flags, mode);
}

#define DYLD_INTERPOSE(replacement, replacee)                              \
  __attribute__((used)) static struct {                                    \
    const void *replacement;                                               \
    const void *replacee;                                                  \
  } _interpose_##replacee __attribute__((section("__DATA,__interpose"))) = { \
      (const void *)(unsigned long)&replacement,                           \
      (const void *)(unsigned long)&replacee,                              \
  };
DYLD_INTERPOSE(my_open, open)
DYLD_INTERPOSE(my_openat, openat)
#else
int open(const char *path, int flags, ...) {
  static int (*real)(const char *, int, ...) = NULL;
  if (!real) real = (int (*)(const char *, int, ...))dlsym(RTLD_NEXT, "open");
  mode_t mode = 0;
  if (flags & O_CREAT) {
    va_list ap;
    va_start(ap, flags);
    mode = (mode_t)va_arg(ap, int);
    va_end(ap);
  }
  opens++;
  return real(path, flags, mode);
}

int openat(int dirfd, const char *path, int flags, ...) {
  static int (*real)(int, const char *, int, ...) = NULL;
  if (!real) real = (int (*)(int, const char *, int, ...))dlsym(RTLD_NEXT, "openat");
  mode_t mode = 0;
  if (flags & O_CREAT) {
    va_list ap;
    va_start(ap, flags);
    mode = (mode_t)va_arg(ap, int);
    va_end(ap);
  }
  openats++;
  return real(dirfd, path, flags, mode);
}
#endif

__attribute__((destructor)) static void report(void) {
  const char *path = getenv("MDBOARD_OPEN_COUNT");
  if (!path) return;
  char buf[128];
  int n = snprintf(buf, sizeof buf, "open=%lu\nopenat=%lu\n", opens, openats);
#if defined(__APPLE__)
  int fd = raw_open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
  if (fd >= 0) {
    ssize_t ignored = syscall(SYS_write, fd, buf, (size_t)n);
    (void)ignored;
    syscall(SYS_close, fd);
  }
#else
  FILE *file = fopen(path, "w");
  if (file) {
    fputs(buf, file);
    fclose(file);
  }
#endif
}
