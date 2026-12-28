#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#define CHECK(x)                                                               \
  do {                                                                         \
    if (!(x)) {                                                                \
      fprintf(stderr, "failed at line %d: %s\n", __LINE__, #x);                \
      exit(1);                                                                 \
    }                                                                          \
  } while (0)
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

enum { THREADS = 4, FLOWS = 8, MAX_BATCH = 32, BINS = 100001 };
enum workload { CACHED, BLOCKED, UPSTREAM, MIXED };
typedef struct {
  unsigned char data[80];
  size_t len;
  int blocked;
} Query;
typedef struct {
  Query query;
  uint64_t start;
} Pending;
typedef struct {
  int fd;
  unsigned seq, waiting, next_id;
  Pending pending[MAX_BATCH * 2];
} Flow;
typedef struct {
  uint64_t sent, ok, bad, unexpected, end, hist[BINS];
} Stats;
static Stats stats[THREADS];
static Query names[2][1000], unique;
static pthread_barrier_t barrier;
static uint64_t start, stop;
static enum workload workload;
static unsigned depth;

static uint64_t now(void) {
  struct timespec t;
  CHECK(!clock_gettime(CLOCK_MONOTONIC, &t));
  return t.tv_sec * 1000000000ULL + t.tv_nsec;
}
static int connection(void) {
  int fd = socket(AF_INET, SOCK_DGRAM, 0);
  struct sockaddr_in addr = {.sin_family = AF_INET,
                             .sin_port = htons(35464),
                             .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
  CHECK(!connect(fd, (void *)&addr, sizeof addr));
  return fd;
}
static Query make_query(const char *label, int kind) {
  Query q = {.data = {[2] = 1, [5] = 1}, .len = 12, .blocked = kind == BLOCKED};
  q.data[q.len++] = strlen(label);
  memcpy(q.data + q.len, label, strlen(label));
  q.len += strlen(label);
  if (kind != BLOCKED) {
    const char *suffix = kind == CACHED ? "cached" : "upstream";
    q.data[q.len++] = strlen(suffix);
    memcpy(q.data + q.len, suffix, strlen(suffix));
    q.len += strlen(suffix);
  }
  memcpy(q.data + q.len, "\7example\0\0\1\0\1", 13);
  q.len += 13;
  return q;
}
static int valid(const Query *q, const unsigned char *p, size_t len) {
  size_t n = q->len;
  return len == n + 16 && (p[2] & 0x82) == 0x80 && !(p[3] & 15) &&
         !memcmp(p + 4, "\0\1\0\1\0\0\0\0", 8) &&
         !memcmp(p + 12, q->data + 12, n - 12) &&
         !memcmp(p + n, "\xc0\x0c\0\1\0\1", 6) &&
         !memcmp(p + n + 10, "\0\4", 2) &&
         !memcmp(p + n + 12, q->blocked ? "\0\0\0\0" : "\xc0\0\2\1", 4);
}
static void fill(Flow *f, unsigned flow, Stats *s) {
  struct mmsghdr messages[MAX_BATCH] = {0};
  struct iovec vec[MAX_BATCH];
  unsigned count = depth - f->waiting;
  uint64_t timestamp = now();
  for (unsigned i = 0; i < count; i++) {
    unsigned seq = f->seq++, id;
    Pending *slot;
    // Keep occupied slots until their reply arrives, even across ID wraps.
    do {
      id = f->next_id++ & 65535;
      slot = &f->pending[id % (2 * MAX_BATCH)];
    } while (slot->start);
    unsigned kind = workload == MIXED ? (seq % 10 == 0   ? UPSTREAM
                                         : seq % 10 <= 3 ? BLOCKED
                                                         : CACHED)
                                      : workload;
    Query *q = &slot->query;
    if (kind == UPSTREAM) {
      *q = unique;
      // Unique miss names across workers, sockets and runs.
      uint64_t key =
          ((start & 0xfffffffULL) << 36) | ((uint64_t)flow << 30) | seq;
      for (int k = 0; k < 16; k++) {
        q->data[14 + k] = "0123456789abcdef"[key & 15];
        key >>= 4;
      }
    } else
      *q = names[kind][(flow * 7919 + seq * 31) % 1000];
    q->data[0] = id >> 8;
    q->data[1] = id;
    slot->start = timestamp;
    vec[i] = (struct iovec){q->data, q->len};
    messages[i].msg_hdr.msg_iov = &vec[i];
    messages[i].msg_hdr.msg_iovlen = 1;
  }
  for (unsigned i = 0; i < count;) {
    int n = sendmmsg(f->fd, messages + i, count - i, 0);
    CHECK(n > 0);
    i += n;
  }
  f->waiting += count;
  s->sent += count;
}
static void *worker(void *arg) {
  unsigned t = (uintptr_t)arg;
  Stats *s = &stats[t];
  Flow flows[FLOWS] = {0};
  for (int j = 0; j < FLOWS; j++) {
    flows[j].fd = connection();
  }
  unsigned char buf[MAX_BATCH][128];
  struct mmsghdr msg[MAX_BATCH] = {0};
  struct iovec io[MAX_BATCH];
  for (int i = 0; i < MAX_BATCH; i++) {
    io[i] = (struct iovec){buf[i], sizeof buf[i]};
    msg[i].msg_hdr.msg_iov = &io[i];
    msg[i].msg_hdr.msg_iovlen = 1;
  }
  pthread_barrier_wait(&barrier);
  pthread_barrier_wait(&barrier);
  for (;;) {
    unsigned outstanding = 0;
    for (unsigned j = 0; j < FLOWS; j++) {
      Flow *f = &flows[j];
      if (f->waiting) {
        int count = recvmmsg(f->fd, msg, depth, MSG_DONTWAIT, NULL);
        CHECK(count >= 0 || errno == EAGAIN || errno == EINTR);
        uint64_t received = now();
        for (int i = 0; i < count; i++) {
          unsigned char *p = buf[i];
          if (msg[i].msg_len < 2) {
            s->unexpected++;
            continue;
          }
          Pending *slot = &f->pending[(p[0] * 256 + p[1]) % (2 * MAX_BATCH)];
          if (!slot->start || memcmp(slot->query.data, p, 2)) {
            s->unexpected++;
            continue;
          }
          uint64_t us = (received - slot->start) / 1000;
          slot->start = 0;
          f->waiting--;
          if (valid(&slot->query, p, msg[i].msg_len)) {
            s->ok++;
            s->hist[us < BINS ? us : BINS - 1]++;
          } else
            s->bad++;
        }
      }
      if (now() < stop && f->waiting < depth)
        fill(f, t * FLOWS + j, s);
      outstanding += f->waiting;
    }
    if (!outstanding || now() > stop + 100000000ULL)
      break;
  }
  s->end = now();
  return NULL;
}
int main(int argc, char **argv) {
  if (argc != 4)
    return 2;
  const char *modes[] = {"cached", "blocked", "upstream", "mixed"};
  for (; workload <= MIXED; workload++)
    if (!strcmp(modes[workload], argv[1]))
      break;
  depth = atoi(argv[2]);
  int seconds = atoi(argv[3]);
  if (workload > MIXED || !depth || depth > MAX_BATCH || seconds < 1 ||
      seconds > 30)
    return 2;
  unique = make_query("u0000000000000000", UPSTREAM);
  for (int i = 0; i < 1000; i++) {
    char label[32];
    sprintf(label, "h%d", i);
    names[0][i] = make_query(label, CACHED);
    sprintf(label, "ad%d", i);
    names[1][i] = make_query(label, BLOCKED);
  }
  if (workload == CACHED || workload == MIXED) {
    int fd = connection();
    alarm(5);
    for (int i = 0; i < 1000; i++) {
      unsigned char buf[128];
      Query *q = &names[0][i];
      CHECK(send(fd, q->data, q->len, 0) == (ssize_t)q->len);
      CHECK(valid(q, buf, recv(fd, buf, sizeof buf, 0)));
    }
    alarm(0);
    close(fd);
  }
  pthread_t threads[THREADS];
  pthread_barrier_init(&barrier, NULL, THREADS + 1);
  for (uintptr_t i = 0; i < THREADS; i++)
    CHECK(!pthread_create(&threads[i], NULL, worker, (void *)i));
  pthread_barrier_wait(&barrier);
  start = now();
  stop = start + seconds * 1000000000ULL;
  pthread_barrier_wait(&barrier);
  Stats total = {0};
  for (int i = 0; i < THREADS; i++) {
    pthread_join(threads[i], NULL);
    Stats *s = &stats[i];
    total.sent += s->sent;
    total.ok += s->ok;
    total.bad += s->bad;
    total.unexpected += s->unexpected;
    if (s->end > total.end)
      total.end = s->end;
    for (int k = 0; k < BINS; k++)
      total.hist[k] += s->hist[k];
  }
  int p50 = 0, p99 = 0;
  for (uint64_t n = 0; n < BINS; n++) {
    if (n)
      total.hist[n] += total.hist[n - 1];
    if (total.hist[n] * 2 < total.ok)
      p50++;
    if (total.hist[n] * 100 < total.ok * 99)
      p99++;
  }
  printf("%.0f %d %d %lu %lu %lu\n", total.ok * 1e9 / (total.end - start), p50,
         p99, total.sent - total.ok - total.bad, total.bad, total.unexpected);
}
