// SPDX-License-Identifier: GPL-3.0-or-later
// Pide una red concreta para un socket, como Network.bindSocket(), y abre una
// conexión sin esperar respuesta. Imprime: uid, si netd lo permite y la
// dirección de origen. Ver ../trial-privileged.sh.
//
//   netselect <netId> <IPv4> <puerto>
#include <android/multinetwork.h>
#include <arpa/inet.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc != 4) return 2;
    // Formato público de net_handle_t: netId en los 32 bits altos y una marca.
    net_handle_t net = (strtoull(argv[1], NULL, 10) << 32) | 0xcafed00dULL;
    int s = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0);
    if (s < 0) {  // sin permiso INTERNET, Android no deja ni crearlo
        printf("%d sin-internet -\n", getuid());
        return 0;
    }
    int denied = android_setsocknetwork(net, s) ? errno : 0;
    struct sockaddr_in to = {.sin_family = AF_INET, .sin_port = htons((uint16_t)atoi(argv[3]))}, me = {0};
    if (inet_pton(AF_INET, argv[2], &to.sin_addr) != 1) return 2;
    connect(s, (struct sockaddr *)&to, sizeof to);
    socklen_t n = sizeof me;
    getsockname(s, (struct sockaddr *)&me, &n);
    char from[INET_ADDRSTRLEN];
    char verdict[16] = "permitido";
    if (denied) snprintf(verdict, sizeof verdict, "errno=%d", denied);
    printf("%d %s %s\n", getuid(), verdict, inet_ntop(AF_INET, &me.sin_addr, from, sizeof from));
    fflush(stdout);
    sleep(1);
    close(s);
    return 0;
}
