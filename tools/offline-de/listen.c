// Android ARMv7 subprocess. Frames: LE u32 byte count + 16 kHz mono PCM16.
// Zero finishes an utterance. Replies: LE u32 byte count + JSON. No audio files.
extern int read(int, void *, unsigned);
extern int write(int, const void *, unsigned);
extern void _exit(int);
extern void vosk_set_log_level(int);
extern void *vosk_model_new(const char *);
extern void *vosk_recognizer_new_grm(void *, float, const char *);
extern int vosk_recognizer_accept_waveform(void *, const char *, int);
extern const char *vosk_recognizer_final_result(void *);
extern void vosk_recognizer_set_words(void *, int);
// Each recognition starts with a length-prefixed UTF-8 JSON phrase list.
static char grammar[65537];
extern void vosk_recognizer_free(void *);
static int transfer(void *buf, unsigned length, int sending) {
    char *p = buf;
    while (length) {
        int n = sending ? write(1, p, length) : read(0, p, length);
        if (n <= 0) return 0;
        length -= n;
        p += n;
    }
    return 1;
}
static int listen(void) {
    vosk_set_log_level(-1);
    void *m = vosk_model_new("vosk-model-small-de-0.15");
    if (!m) return 2;
    unsigned ready = 2;
    if (!transfer(&ready, 4, 1)) return 0;
    for (;;) {
        unsigned n;
        if (!transfer(&n, 4, 0)) return 0;
        if (!n || n >= sizeof(grammar) || !transfer(grammar, n, 0)) return 8;
        grammar[n] = 0;
        if (!transfer(&n, 4, 0)) return 0;
        void *r = vosk_recognizer_new_grm(m, 16000.f, grammar);
        if (!r) return 3;
        vosk_recognizer_set_words(r, 1);
        char pcm[8192];
        while (n) {
            if (n > sizeof(pcm) || n % 2 || !transfer(pcm, n, 0)) return 4;
            if (vosk_recognizer_accept_waveform(r, pcm, n) < 0) return 5;
            if (!transfer(&n, 4, 0)) return 0;
        }
        const char *s = vosk_recognizer_final_result(r);
        if (!s) return 6;
        unsigned len = 0;
        while (len < 16384 && s[len]) ++len;
        if (!transfer(&len, 4, 1) || !transfer((void *)s, len, 1)) return 7;
        vosk_recognizer_free(r);
    }
}
// No argv, environment processing or C++ objects in this shim. Bionic and
// libvosk are loaded by the device's Android dynamic linker.
void _start(void) { _exit(listen()); }
