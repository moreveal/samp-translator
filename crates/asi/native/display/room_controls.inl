// Static host labels keep their original IDs. A widget computes its ID
// before measuring the visible part. Plain and clipped labels then pass
// that same byte span to the host draw list.
extern "C" unsigned room_control_label(unsigned, const char *, unsigned, char *);
extern "C" bool room_control_current(unsigned);
extern "C" void room_control_drawn();

namespace room::controls {
using namespace discovery;
struct Layout {
    Code measure = nullptr, add = nullptr, plain = nullptr, clipped = nullptr;
    Code base = nullptr;
    bool extended = false;
    Code combo = nullptr, preview = nullptr, panelSize = nullptr, panelDraw = nullptr, shortAdd = nullptr;
    Code fieldSize = nullptr, wrapped = nullptr;
    const void *const *context = nullptr;
    unsigned fontOffset = 0;
    Code fontMeasure = nullptr, tabSize = nullptr, tabDraw = nullptr;
    std::array<Span, 8> literals{};
};

extern "C" bool room_find_controls(Code, unsigned, Code *);

bool identify(HMODULE module, Layout &out) {
    unsigned used = 0;
    bool conflict = false;
    out.base = reinterpret_cast<Code>(module);
    if (!compat::forEachSpan<false>(module, [&](Code p, unsigned n) {
        if (used < out.literals.size()) out.literals[used++] = {p, p+n};
    }) || !used) return false;
    if (!compat::forEachCode(module, [&](Code start, unsigned length) {
        Code sites[17]{};
        if (!room_find_controls(start, length, sites)) return;
        if (out.measure) { conflict = true; return; }
        out.extended = sites[16] != nullptr;
        out.measure = sites[0];
        out.add = sites[1];
        out.plain = sites[2];
        out.clipped = sites[3];
        out.combo = sites[4];
        out.preview = sites[5];
        out.panelSize = sites[6];
        out.panelDraw = sites[7];
        out.shortAdd = sites[8];
        out.fieldSize = sites[9];
        out.wrapped = sites[10];
        out.fontMeasure = sites[11];
        out.tabSize = sites[12];
        out.tabDraw = sites[13];
        compat::Image image{reinterpret_cast<unsigned char *>(module), 0};
        if (sites[14] && sites[15] && image.open() &&
            image.contains(const_cast<unsigned char *>(sites[14]), 4, IMAGE_SCN_MEM_WRITE)) {
            out.context = reinterpret_cast<const void *const *>(sites[14]);
            out.fontOffset = uintptr_t(sites[15]);
        }
    })) return false;
    return !conflict && out.measure && out.add;
}

unsigned literal(const Layout &owner, const char *text, const char *end) {
    if (!text) return 0;
    auto p = reinterpret_cast<Code>(text);
    for (auto section : owner.literals) {
        if (!section.contains(p, 1)) continue;
        auto limit = std::min<size_t>(257, section.end-p);
        if (end) {
            auto n = uintptr_t(end) - uintptr_t(text);
            if (n > limit) return 0;
            limit = n;
        }
        for (unsigned i = 0; i < limit; ++i) {
            if (!text[i] || (text[i] == '#' && i+1 < limit && text[i+1] == '#')) return i;
        }
        return end && limit <= 256 ? unsigned(limit) : 0;
    }
    return 0;
}

struct Label {
    const char *begin = nullptr;
    unsigned length = 0, epoch = 0;
    bool panel = false, wrapped = false;
    char value[801]{};
};
struct Measurements {
    std::array<Label, 8> items{};
    unsigned next = 0;
    Label &start(const char *text, unsigned n, bool panel, bool wrapped = false) {
        for (auto &old : items) if (old.begin == text) old.begin = nullptr;
        auto &slot = items[next++ % items.size()];
        slot.begin = text;
        slot.length = n;
        slot.epoch = 0;
        slot.panel = panel;
        slot.wrapped = wrapped;
        return slot;
    }
    Label *take(const Layout &owner, Code caller, const char *text, const char *end) {
        if (!caller || (caller != owner.plain && caller != owner.clipped &&
                        caller != owner.wrapped && caller != owner.panelDraw))
            return nullptr;
        for (auto &label : items) {
            if (text && label.begin == text && label.epoch && end == text + label.length &&
                label.panel == (caller == owner.panelDraw) && label.wrapped == (caller == owner.wrapped)) {
                label.begin = nullptr;
                return &label;
            }
        }
        return nullptr;
    }
    void clear() { for (auto &item : items) item.begin = nullptr; }
};
thread_local Measurements labels;
thread_local bool inSettings = false;
Layout host;
using Settings = void (__cdecl *)(const float *);
using BeginCombo = bool (__cdecl *)(const char *, const char *, unsigned);
Settings settings = nullptr;
BeginCombo beginCombo = nullptr;

void __cdecl onSettings(const float *position) {
    auto before = inSettings;
    labels.clear();
    inSettings = true;
    settings(position);
    inSettings = before;
    labels.clear();
}

// Translate a literal preview only. A selected system font name and
// user-supplied values live outside the read-only caption table.
bool __cdecl onPreview(const char *id, const char *preview, unsigned flags) {
    char value[801]{};
    auto n = inSettings ? literal(host, preview, nullptr) : 0;
    if (n && !preview[n] && room_control_label(uintptr_t(preview) - uintptr_t(host.base),
                                               preview, n, value) && fallback::apply(value)) {
        preview = value;
    }
    return beginCombo(id, preview, flags);
}

// Room tabs pass a NUL-terminated dynamic title to both calls. The badge
// uses the same font between them. Only pair the two verified title sites.
struct Tab {
    Label label{};
    const void *font = nullptr;
    char source[257]{};

    Label *begin(const Layout &owner, Code caller, const void *face, const char *text, const char *end) {
        if (!caller || caller != owner.tabSize) return nullptr;
        label.begin = nullptr;
        if (!face || !text || end) return nullptr;
        auto n = strnlen_s(text, sizeof source);
        if (!n || n >= sizeof source) return nullptr;
        memcpy(source, text, n+1);
        font = face;
        label.begin = text;
        label.length = unsigned(n);
        label.epoch = 0;
        return &label;
    }
    Label *take(const Layout &owner, Code caller, const void *face, const char *text, const char *end) {
        if (!caller || caller != owner.tabDraw) return nullptr;
        auto expected = label.begin;
        label.begin = nullptr;
        if (!expected || expected != text || font != face || end || !label.epoch ||
            strnlen_s(text, sizeof source) != label.length || memcmp(text, source, label.length))
            return nullptr;
        return &label;
    }
};
thread_local Tab tab;
using FontMeasure = float *(__thiscall *)(void *, float *, const char *, const char *, unsigned, float);
FontMeasure fontMeasure = nullptr;
using Short = void (__thiscall *)(void *, const float *, unsigned, const char *, const char *, unsigned, unsigned);
Short panelDraw = nullptr;
std::atomic<unsigned> status{};

using Getter = bool (__cdecl *)(void *, int, const char **);
using Combo = bool (__cdecl *)(const char *, int *, Getter, void *, int, int);
Combo combo = nullptr;
struct Options {
    Getter get;
    void *data;
    const char *value = nullptr;
    char preview[801]{};
};
thread_local Options *options = nullptr;
bool __cdecl option(void *context, int index, const char **value) {
    auto list = static_cast<Options *>(context);
    bool ok = list->get(list->data, index, value);
    list->value = ok && value ? *value : nullptr;
    if (list->value && _ReturnAddress() == host.preview) {
        auto n = strnlen_s(list->value, 257);
        if (n && n <= 256 && room_control_label(0, list->value, unsigned(n), list->preview)) {
            fallback::apply(list->preview);
            *value = list->preview;
        }
    }
    return ok;
}
bool __cdecl onCombo(const char *label, int *index, Getter get, void *data, int count, int height) {
    if (!get || !literal(host, label, nullptr)) return combo(label, index, get, data, count, height);
    Options list{get, data};
    auto previous = options;
    options = &list;
    bool changed = combo(label, index, option, &list, count, height);
    options = previous;
    return changed;
}

const char *measurement(Code caller, const char *text, const char *end, bool hide, float wrap) {
    if (status == 3 && (host.extended || inSettings) && text && wrap <= 0) {
        bool panel = panelDraw && caller == host.panelSize;
        bool choice = options && options->value == text && hide;
        bool field = (end || inSettings) && caller == host.fieldSize;
        unsigned n = (hide || field || inSettings) ? literal(host, text, end) : 0;
        unsigned key = uintptr_t(text) - uintptr_t(host.base);
        if (panel || choice) {
            // The synchronous host call owns the NUL-terminated string.
            auto count = end ? uintptr_t(end) - uintptr_t(text) : strnlen_s(text, 257);
            n = count <= 256 ? unsigned(count) : 0;
            if (hide)
                for (unsigned i = 0; i+1 < n; ++i)
                    if (text[i] == '#' && text[i+1] == '#') { n = i; break; }
            key = 0;
        }
        if (n) {
            auto &item = labels.start(text, n, panel, field);
            item.epoch = room_control_label(key, text, n, item.value);
            if (item.epoch && fallback::apply(item.value))
                return item.value;
            item.epoch = 0;
        }
    }
    return nullptr;
}

float *__fastcall sizeTab(void *font, void *, float *out, const char *text, const char *end,
                          unsigned flags, float wrap) {
    auto caller = static_cast<Code>(_ReturnAddress());
    if (auto item = tab.begin(host, caller, font, text, end)) {
        item->epoch = room_control_label(0, text, item->length, item->value);
        if (item->epoch) {
            fallback::apply(item->value, font);
            text = item->value;
        }
    }
    // The host computes the background, badge position, click rectangle
    // and advance to the next tab from this width.
    return fontMeasure(font, out, text, end, flags, wrap);
}

const char *paint(Code caller, void *font, const char *text, const char *end) {
    if (status != 3 || (!host.extended && !inSettings)) return nullptr;
    auto item = caller == host.tabDraw ? tab.take(host, caller, font, text, end)
                                       : labels.take(host, caller, text, end);
    if (!item || !room_control_current(item->epoch)) return nullptr;
    room_control_drawn();
    return item->value;
}

void __fastcall paintPanel(void *list, void *, const float *pos, unsigned color,
                           const char *text, const char *end, unsigned first, unsigned second) {
    auto caller = static_cast<Code>(_ReturnAddress());
    if (caller == host.panelDraw) {
        auto item = labels.take(host, caller, text, end);
        if (item && room_control_current(item->epoch)) {
            text = item->value;
            end = text + strlen(text);
            room_control_drawn();
        }
    }
    panelDraw(list, pos, color, text, end, first, second);
}

void attach(const Layout &layout, const engine::Layout &spans) {
    host = layout;
    fallback::fontOffset = host.fontOffset;
    fallback::context = host.context;
    status = 3;
    if (!host.extended) {
        if (status == 3 && (!spans.settings ||
            !room_attach(spans.settings, reinterpret_cast<void *>(onSettings), reinterpret_cast<void **>(&settings)))) {
            status = spans.settings ? 2 : 1;
        }
        if (status == 3 && spans.preview)
            room_attach(spans.preview, reinterpret_cast<void *>(onPreview), reinterpret_cast<void **>(&beginCombo));
        return;
    }
    if (status == 3 && host.fontMeasure)
        room_attach(const_cast<unsigned char *>(host.fontMeasure), reinterpret_cast<void *>(sizeTab),
                    reinterpret_cast<void **>(&fontMeasure));
    if (status == 3 && host.shortAdd)
        room_attach(const_cast<unsigned char *>(host.shortAdd), reinterpret_cast<void *>(paintPanel),
                    reinterpret_cast<void **>(&panelDraw));
    if (status == 3 && host.combo)
        room_attach(const_cast<unsigned char *>(host.combo), reinterpret_cast<void *>(onCombo),
                    reinterpret_cast<void **>(&combo));
}
}
void room_frame() {
    room::engine::advance();
    room_refresh_fonts();
    if (room::controls::status == 3) {
        room::controls::labels.clear();
        room::controls::tab.label.begin = nullptr;
    }
}
extern "C" unsigned room_controls_extra() {
    return ((room::controls::combo || room::controls::beginCombo) ? 1u : 0u) | (room::controls::panelDraw ? 2u : 0u) |
           (room::controls::host.wrapped ? 4u : 0u) | (room::controls::fontMeasure ? 8u : 0u);
}
extern "C" unsigned room_controls_status() { return room::controls::status.load(); }
