// The bell of `bell.blood` on Windows, which has no socketpair of its own.
#include <winsock2.h>
#include <ws2tcpip.h>

// Two connected sockets on the loopback, of which neither ever waits.
int socketpair(int domain, int kind, int protocol, int *out) {
    (void)domain; (void)kind; (void)protocol;
    WSADATA data;
    if (WSAStartup(MAKEWORD(2, 2), &data) != 0) return -1;
    struct sockaddr_in at = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}, who = {0}, me = {0};
    int len = sizeof at, who_len = sizeof who, me_len = sizeof me;
    SOCKET door = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP), a = INVALID_SOCKET, b = INVALID_SOCKET;
    if (door == INVALID_SOCKET || bind(door, (struct sockaddr *)&at, len) != 0 || listen(door, 1) != 0 || getsockname(door, (struct sockaddr *)&at, &len) != 0) goto bad;
    a = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (a == INVALID_SOCKET || connect(a, (struct sockaddr *)&at, len) != 0) goto bad;
    b = accept(door, (struct sockaddr *)&who, &who_len);
    // Another program could have knocked in between.
    if (b == INVALID_SOCKET || getsockname(a, (struct sockaddr *)&me, &me_len) != 0 || me.sin_port != who.sin_port) goto bad;
    u_long on = 1;
    BOOL now = TRUE;
    if (ioctlsocket(a, FIONBIO, &on) != 0 || ioctlsocket(b, FIONBIO, &on) != 0) goto bad;
    setsockopt(a, IPPROTO_TCP, TCP_NODELAY, (const char *)&now, sizeof now);
    setsockopt(b, IPPROTO_TCP, TCP_NODELAY, (const char *)&now, sizeof now);
    closesocket(door);
    out[0] = (int)a;
    out[1] = (int)b;
    return 0;
bad:
    if (door != INVALID_SOCKET) closesocket(door);
    if (a != INVALID_SOCKET) closesocket(a);
    if (b != INVALID_SOCKET) closesocket(b);
    return -1;
}
