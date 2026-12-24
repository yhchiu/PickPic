/* Stands in for Pageant in tools/smoke-windows.sh: passes requests on to the
 * ssh-agent behind 127.0.0.1:2200. */
#include <winsock2.h>
#include <windows.h>

static int transfer(unsigned char *data, int limit) {
    struct sockaddr_in address = {0};
    int got = 0, n, length = 4 + (data[0] << 24 | data[1] << 16 | data[2] << 8 | data[3]);
    SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
    address.sin_family = AF_INET;
    address.sin_port = htons(2200);
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (length > limit || connect(s, (struct sockaddr *)&address, sizeof address)) return 0;
    send(s, (char *)data, length, 0);
    length = 4;
    while (got < length && (n = recv(s, (char *)data + got, limit - got, 0)) > 0) {
        got += n;
        if (got >= 4) length = 4 + (data[0] << 24 | data[1] << 16 | data[2] << 8 | data[3]);
    }
    closesocket(s);
    return got == length;
}

static LRESULT CALLBACK handle(HWND window, UINT message, WPARAM w, LPARAM l) {
    COPYDATASTRUCT *copied = (COPYDATASTRUCT *)l;
    if (message == WM_COPYDATA && copied->dwData == 0x804E50BA) {
        HANDLE mapping = OpenFileMappingA(FILE_MAP_WRITE, FALSE, copied->lpData);
        unsigned char *data = MapViewOfFile(mapping, FILE_MAP_WRITE, 0, 0, 0);
        int done = data && transfer(data, 8192);
        if (data) UnmapViewOfFile(data);
        CloseHandle(mapping);
        return done;
    }
    return DefWindowProcA(window, message, w, l);
}

int WINAPI WinMain(HINSTANCE instance, HINSTANCE previous, LPSTR line, int show) {
    WNDCLASSA class = {0};
    WSADATA data;
    MSG message;
    WSAStartup(MAKEWORD(2, 2), &data);
    class.lpfnWndProc = handle;
    class.hInstance = instance;
    class.lpszClassName = "Pageant";
    RegisterClassA(&class);
    CreateWindowA("Pageant", "Pageant", 0, 0, 0, 0, 0, NULL, NULL, instance, NULL);
    while (GetMessageA(&message, NULL, 0, 0) > 0) DispatchMessageA(&message);
    return 0;
}
