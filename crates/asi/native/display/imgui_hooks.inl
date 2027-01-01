namespace room::engine {
// Each module can carry its own ImGui context. A second text engine must
// neither disable the first nor borrow its trampoline, fonts or evidence.
constexpr unsigned capacity = 8;
Host hosts[capacity];
thread_local std::unique_ptr<Matcher> streams[capacity];
std::atomic<unsigned> generation{1};
void advance() { generation.fetch_add(1, std::memory_order_release); }

Matcher &stream(unsigned index) {
    auto &s = streams[index];
    if (!s) s = std::make_unique<Matcher>();
    auto tick = generation.load(std::memory_order_acquire);
    if (s->tick != tick) s->update(current(), tick);
    return *s;
}

float *measured(unsigned index, const unsigned char *site, float *out, const char *text,
                const char *end, bool hide, float wrap) {
    auto &host = hosts[index];
    if (!host.ready.load(std::memory_order_acquire)) return host.measure(out, text, end, hide, wrap);
    if (host.labels) {
        if (auto caption = controls::measurement(site, text, end, hide, wrap))
            return host.measure(out, caption, nullptr, false, wrap);
    }
    auto result = host.measure(out, text, end, hide, wrap);
    // Keep only borrowed pointer identities and the reported size. No
    // input or unknown widget string enters the translation queue.
    if (!hide && wrap <= 0 && !controls::inSettings) stream(index).size(text, end, out);
    return result;
}

void painted(unsigned index, void *list, const Paint &p, const char *text,
             const char *end, float wrap, const void *clip) {
    auto &host = hosts[index];
    if (host.ready.load(std::memory_order_acquire)) {
        if (host.labels) {
            if (auto caption = controls::paint(static_cast<const unsigned char *>(p.site), p.font, text, end)) {
                host.paint(list, p, caption, caption + strlen(caption), wrap, clip);
                return;
            }
        }
        if ((host.shape.valid() || activeSpan) && !controls::inSettings)
            return stream(index).paint(host, list, p, text, end, wrap, clip);
    }
    host.paint(list, p, text, end, wrap, clip);
}

template<unsigned I> struct Callbacks {
    static void __cdecl emit(const float *position, unsigned color, const char *s, unsigned count) {
        auto &host = hosts[I];
        auto site = _ReturnAddress();
        if (!host.ready.load(std::memory_order_acquire) ||
            std::find(host.callers.begin(), host.callers.end(), site) == host.callers.end()) {
            Scope clear(nullptr);
            return host.emit(position,color,s,count);
        }
        Direct span{&host,position,s,count,color};
        Scope scoped(&span);
        host.emit(position,color,s,count);
    }
    static float *__cdecl measure(float *out, const char *text, const char *end, bool hide, float wrap) {
        return measured(I, static_cast<const unsigned char *>(_ReturnAddress()), out, text, end, hide, wrap);
    }
    static void __fastcall basic(void *list, void *, void *font, float px, const float *pos, unsigned color,
                                 const char *text, const char *end, float wrap, const void *clip) {
        if (!pos) return hosts[I].standard(list, font, px, pos, color, text, end, wrap, clip);
        painted(I, list, {font, {pos[0], pos[1]}, px, color, 0, 0, _ReturnAddress()}, text, end, wrap, clip);
    }
    static void __fastcall extra(void *list, void *, void *font, float px, const float *pos, unsigned color,
                                 const char *text, const char *end, float wrap, const void *clip,
                                 unsigned first, unsigned second) {
        if (!pos) return hosts[I].extended(list, font, px, pos, color, text, end, wrap, clip, first, second);
        painted(I, list, {font, {pos[0], pos[1]}, px, color, first, second, _ReturnAddress()}, text, end, wrap, clip);
    }
};

template<unsigned I = 0>
bool attach(unsigned index, const Layout &layout) {
    if (index != I) {
        if constexpr (I+1 < capacity) return attach<I+1>(index, layout);
        return false;
    }
    auto &host = hosts[I];
    using C = Callbacks<I>;
    auto painter = layout.extended ? reinterpret_cast<void *>(C::extra) : reinterpret_cast<void *>(C::basic);
    auto slot = layout.extended ? reinterpret_cast<void **>(&host.extended)
                                : reinterpret_cast<void **>(&host.standard);
    if (!room_attach(layout.addText, painter, slot) ||
        !room_attach(layout.measure, reinterpret_cast<void *>(C::measure), reinterpret_cast<void **>(&host.measure)))
        return false;
    if (layout.emitter && room_attach(layout.emitter, reinterpret_cast<void *>(C::emit),
                                     reinterpret_cast<void **>(&host.emit))) {
        host.callers = layout.callers;
        record(Stage::EmitterReady);
    }
    return true;
}

extern "C" unsigned chat_presentation(uintptr_t, const char *, unsigned, char *, unsigned, unsigned);
bool install(const compat::Candidate<Layout> &candidate, unsigned index, bool menu, bool fonts) {
    auto &layout = candidate.layout;
    auto module = candidate.module;
    controls::Layout labels{};
    bool paired = menu && controls::identify(module, labels) &&
                  layout.measure == labels.measure && layout.addText == labels.add;
    if (!layout.shape.valid()) record(Stage::UnsupportedMesh);
    if ((!layout.shape.valid() && !paired && !layout.emitter) || !attach(index, layout)) {
        // Even a single pass-through callback needs the module to stay resident.
        if (!hosts[index].standard && !hosts[index].extended) FreeLibrary(module);
        return false;
    }
    if (paired) controls::attach(labels, layout);
    else if (menu) controls::status = 1;
    auto &host = hosts[index];
    host.shape = layout.shape;
    if (host.emit) host.delivery = chat_presentation;
    host.labels = paired;
    host.fonts = fonts;
    if (fonts) {
        if (layout.extended) atlas::attach(module);
        else atlas::dynamic::attach(layout);
    }
    host.ready.store(true, std::memory_order_release);
    return true;
}
} // namespace room::engine
