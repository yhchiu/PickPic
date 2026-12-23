/* Stands in for ffmpeg.exe in the Windows smoke test, which is about what
 * PickPic hands over: it keeps every raw sound it is given as heard-HZ-CHANNELS-N.raw
 * in the current directory. That the real ffmpeg accepts the same arguments is
 * covered by the end-to-end test on Linux. */
#include <fcntl.h>
#include <io.h>
#include <stdio.h>
#include <string.h>

static int copy(FILE *from, const char *to) {
    static char buffer[1 << 16];
    size_t count;
    FILE *out = fopen(to, "wb");
    if (!from || !out) return 1;
    while ((count = fread(buffer, 1, sizeof buffer, from)) > 0) fwrite(buffer, 1, count, out);
    return fclose(out);
}

int main(int argc, char **argv) {
    const char *rate = "", *channels = "", *output = argv[argc - 1];
    int i, sounds = 0, raw = 0, failed = 0;
    if (argc == 2 && !strcmp(argv[1], "-version")) return 0;
    _setmode(_fileno(stdin), _O_BINARY);
    for (i = 1; i + 1 < argc; i++) {
        if (!strcmp(argv[i], "-ar")) rate = argv[i + 1];
        if (!strcmp(argv[i], "-ac")) channels = argv[i + 1];
        if (!strcmp(argv[i], "-f")) raw = !strcmp(argv[i + 1], "s16le");
        if (!strcmp(argv[i], "-i")) {
            if (!strcmp(argv[i + 1], "-")) {
                failed |= copy(stdin, output);
            } else if (raw) {
                char name[100];
                FILE *in = fopen(argv[i + 1], "rb");
                snprintf(name, sizeof name, "heard-%s-%s-%d.raw", rate, channels, ++sounds);
                failed |= copy(in, name);
            } else {
                failed |= copy(fopen(argv[i + 1], "rb"), output);
            }
            raw = 0;
        }
    }
    return failed;
}
