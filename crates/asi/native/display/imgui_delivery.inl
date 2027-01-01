// Scope of a verified counted text emitter. Never read the caller's
// private object, container, string layout or optional prefix. Forward
// the exact source to the emitter and pair only its own ImGui draws.
struct Direct {
    const Host *host;
    const float *position;
    const char *text;
    unsigned length, color;
    bool queried = false;
    unsigned answerLength = 0;
    char answer[8193];

    bool matches(const Host &h, const Paint &p, const char *s, const char *end) const {
        return host == &h && position && text && length && length <= 4096 &&
               text == s && end && uintptr_t(end)-uintptr_t(s) == length &&
               fabsf(position[0]-p.pos.x) <= 8 && fabsf(position[1]-p.pos.y) <= 8;
    }

    const char *present() {
        // The outline and foreground must observe one immutable answer,
        // even if the worker completes between calls.
        if (!queried) {
            queried = true;
            record(Stage::Delivery);
            chat_event(1u << 27);
            auto count = host->delivery(uintptr_t(text), text, length, answer, sizeof answer, rgb(color));
            if (count && count < sizeof answer &&
                (count != length || memcmp(answer, text, count)) &&
                (!host->fonts || fallback::apply(answer))) {
                answerLength = unsigned(strlen(answer));
            }
        }
        return answerLength ? answer : nullptr;
    }
};
thread_local Direct *activeSpan = nullptr;
struct Scope {
    Direct *previous;
    explicit Scope(Direct *span) : previous(activeSpan) { activeSpan = span; }
    ~Scope() { activeSpan = previous; }
};
