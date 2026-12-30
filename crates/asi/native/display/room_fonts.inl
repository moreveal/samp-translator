// Keep range tables and borrowed font bytes alive across device resets.
// Custom faces retain the host's normal merge order and font selection.
extern "C" void room_font_event(unsigned);
namespace room::atlas {
enum class Script { Base, Greek, Hebrew, Arabic, Korean, Chinese, Japanese, Count };
Script script(const char *code) {
    if (!strcmp(code, "el")) return Script::Greek;
    if (!strcmp(code, "he")) return Script::Hebrew;
    if (!strcmp(code, "ar")) return Script::Arabic;
    if (!strcmp(code, "ko")) return Script::Korean;
    if (!strcmp(code, "zh")) return Script::Chinese;
    if (!strcmp(code, "ja")) return Script::Japanese;
    return Script::Base;
}

using Ranges = std::vector<unsigned>;
using Getter = const unsigned *(__thiscall *)(void *);
Getter original = nullptr;
Layout host;
struct Blob { const void *data; unsigned size; };
static_assert(sizeof(Blob) == 8);
struct Plan {
    Ranges glyphs, missing;
    const Blob *supplement = nullptr;
};
Plan plans[unsigned(Script::Count)];
std::atomic<const Plan *> pending{}, active{};
using Pair = bool (__thiscall *)(void *, float, float, const Blob *, const Blob *, const Blob *, bool, bool);
Pair pair = nullptr;
// Only the extra face we supply gets the narrower range. A user-selected
// face retains every native range as well as the requested extensions.
thread_local const Plan *merging = nullptr;

// Open only a local installed font. The renderer borrows the read-only
// mapping just like its other resident faces. No installation or download.
struct File {
    Blob blob{};
    bool tried = false;
    const Blob *open(const wchar_t *name) {
        if (tried) return blob.data ? &blob : nullptr;
        tried = true;
        wchar_t path[MAX_PATH]{};
        auto n = GetWindowsDirectoryW(path, MAX_PATH);
        if (!n || n >= MAX_PATH || wcscat_s(path, L"\\Fonts\\") || wcscat_s(path, name))
            return nullptr;
        auto file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE,
                                nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (file == INVALID_HANDLE_VALUE) return nullptr;
        LARGE_INTEGER size{};
        auto valid = GetFileSizeEx(file, &size) && size.QuadPart >= 12 && size.QuadPart <= 48 * 1024 * 1024;
        auto mapping = valid ? CreateFileMappingW(file, nullptr, PAGE_READONLY, 0, 0, nullptr) : nullptr;
        CloseHandle(file);
        if (!mapping) return nullptr;
        auto view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
        CloseHandle(mapping);
        if (!view) return nullptr;
        if (memcmp(view, "\0\x01\0\0", 4) && memcmp(view, "ttcf", 4)) {
            UnmapViewOfFile(view);
            return nullptr;
        }
        blob = {view, size.LowPart};
        return &blob;
    }
    ~File() { if (blob.data) UnmapViewOfFile(blob.data); }
};

const Blob *systemFace(Script kind) {
    static File latin, backup, korean, chinese, japanese;
    const Blob *face = nullptr;
    if (kind == Script::Korean) face = korean.open(L"malgunbd.ttf");
    if (kind == Script::Chinese) face = chinese.open(L"msyhbd.ttc");
    if (kind == Script::Japanese) face = japanese.open(L"meiryob.ttc");
    if (!face) face = latin.open(L"arialbd.ttf");
    return face ? face : backup.open(L"seguisb.ttf");
}
std::atomic<unsigned> installed{};

Ranges ranges(Script kind) {
    switch (kind) {
    case Script::Base:
        return {0x100,0x24f, 0x300,0x36f, 0x500,0x52f, 0x1c80,0x1c8f,
                0x1e00,0x1eff, 0x2c60,0x2c7f, 0x2de0,0x2dff, 0xa640,0xa69f,
                0xa720,0xa7ff, 0xab30,0xab6f, 0};
    case Script::Greek: return {0x370,0x3ff, 0x1f00,0x1fff, 0};
    case Script::Hebrew: return {0x590,0x5ff, 0xfb1d,0xfb4f, 0};
    case Script::Arabic: return {0x600,0x6ff, 0x750,0x77f, 0xfb50,0xfdff, 0xfe70,0xfeff, 0};
    case Script::Korean: {
        // KS X 1001 common syllables. Loading all Hangul eight times
        // can exceed the host's maximum DX9 texture dimensions.
        Ranges out{0x3130,0x318f};
        for (int lead = 0xb0; lead <= 0xc8; ++lead) {
            for (int trail = 0xa1; trail <= 0xfe; ++trail) {
                char pair[] = {char(lead), char(trail)};
                wchar_t c;
                if (MultiByteToWideChar(949, MB_ERR_INVALID_CHARS, pair, 2, &c, 1) == 1)
                    out.insert(out.end(), {unsigned(c), unsigned(c)});
            }
        }
        out.push_back(0);
        return out;
    }
    case Script::Chinese:
    case Script::Japanese: {
        ImFontAtlas atlas;
        auto p = kind == Script::Chinese ? atlas.GetGlyphRangesChineseSimplifiedCommon()
                                         : atlas.GetGlyphRangesJapanese();
        Ranges out;
        for (; *p; p += 2)
            if (p[0] >= 0x3000 && p[0] < 0xfffd)
                out.insert(out.end(), {unsigned(p[0]), unsigned(p[1])});
        out.push_back(0);
        return out;
    }
    default: return {0};
    }
}

// Subtract the host's sorted intervals from the union. Compare coverage,
// not the number of intervals (adjacent and coalesced ranges are equivalent).
Ranges difference(const Ranges &all, const unsigned *native) {
    Ranges gaps;
    for (auto p = all.data(); *p; p += 2) {
        unsigned next = p[0], end = p[1];
        while (*native && native[0] <= end) {
            if (next < native[0]) gaps.insert(gaps.end(), {next, native[0] - 1});
            next = native[1] + 1;
            native += 2;
        }
        if (next <= end) gaps.insert(gaps.end(), {next, end});
    }
    if (!gaps.empty()) gaps.push_back(0);
    return gaps;
}

Plan prepare(Script kind, const Layout &layout) {
    Ranges result(layout.ranges, layout.ranges + layout.count);
    auto base = ranges(Script::Base);
    result.insert(result.end(), base.begin(), base.end());
    if (kind != Script::Base) {
        auto extra = ranges(kind);
        result.pop_back();
        result.insert(result.end(), extra.begin(), extra.end());
    }
    // Keep host ranges sorted and non-overlapping for every builder.
    std::vector<std::pair<unsigned, unsigned>> intervals;
    for (auto p = result.data(); *p; p += 2) intervals.emplace_back(p[0], p[1]);
    std::sort(intervals.begin(), intervals.end());
    result.clear();
    for (auto [lo, hi] : intervals) {
        if (result.empty() || lo > result.back() + 1)
            result.insert(result.end(), {lo, hi});
        else
            result.back() = std::max(result.back(), hi);
    }
    result.push_back(0);
    auto gaps = difference(result, layout.ranges);
    return {std::move(result), std::move(gaps)};
}

const unsigned *select(const Layout &layout, Code caller, const unsigned *native,
                       const Plan *plan, const Plan *extra) {
    if (!plan || plan->missing.empty() || !caller || native != layout.ranges ||
        std::find(layout.callers.begin(), layout.callers.end(), caller) == layout.callers.end())
        return native;
    if (extra == plan && (caller == layout.callers[1] || caller == layout.callers[3]))
        return plan->missing.data();
    return plan->glyphs.data();
}

const unsigned *__fastcall onRanges(void *atlas, void *) {
    auto caller = static_cast<Code>(_ReturnAddress());
    auto native = original(atlas);
    auto plan = merging ? merging : active.load(std::memory_order_acquire);
    auto result = select(host, caller, native, plan, merging);
    if (result != native) room_font_event(2);
    return result;
}

const Blob *supplement(const Plan *plan, unsigned index, const Blob *custom) {
    // A selected custom font, even one that failed to load, is never
    // replaced. A null slot is a different registration (e.g. a heading).
    if (!plan || plan->missing.empty() || !plan->supplement || index || !custom || custom->data) return custom;
    return plan->supplement;
}

bool __fastcall onPair(void *owner, void *, float size, float stroke, const Blob *main,
                       const Blob *icons, const Blob *custom, bool scale, bool emoji) {
    auto plan = active.load(std::memory_order_acquire);
    auto extra = plan ? supplement(plan, *host.selection, custom) : custom;
    auto previous = merging;
    merging = extra != custom ? plan : nullptr;
    if (merging) room_font_event(4);
    bool ok = pair(owner, size, stroke, main, icons, extra, scale, emoji);
    merging = previous;
    return ok;
}

void attach(HMODULE module) {
    Layout layout{};
    if (!identify(module, layout)) { installed = 1; return; }
    host = layout;
    installed = 4; // Verified. Wait for the first language that needs additional ranges.
}

void enable() {
    installed = room_attach(const_cast<unsigned char *>(host.getter), reinterpret_cast<void *>(onRanges),
                            reinterpret_cast<void **>(&original)) ? 3 : 2;
    if (installed == 3 && host.pair)
        room_attach(const_cast<unsigned char *>(host.pair), reinterpret_cast<void *>(onPair),
                    reinterpret_cast<void **>(&pair));
}

bool request(volatile char *flag) {
    // Coalesce with any pending host request. Never clear a host flag.
    auto old = _InterlockedCompareExchange8(flag, 1, 0);
    return old == 0 || old == 1;
}
}

extern "C" bool room_font_pair_available() { return room::atlas::pair != nullptr; }
extern "C" unsigned room_font_status() { return room::atlas::installed.load(); }

// Called on the session thread after a settings change, never while drawing.
extern "C" void room_font_language(const char *code) {
    using namespace room::atlas;
    if (installed != 4 && installed != 3) return;
    auto kind = script(code);
    auto &plan = plans[unsigned(kind)];
    if (plan.glyphs.empty()) {
        plan = prepare(kind, host);
        if (!plan.missing.empty()) {
            if (installed == 4) enable();
            if (installed != 3) { room_font_event(7); return; }
            if (pair) plan.supplement = systemFace(kind);
            if (!plan.supplement) room_font_event(5);
        } else {
            room_font_event(6);
        }
    }
    pending.store(plan.missing.empty() ? nullptr : &plan, std::memory_order_release);
}

void room_refresh_fonts() {
    using namespace room::atlas;
    auto plan = pending.load(std::memory_order_acquire);
    // Returning to a covered script after an override restores native
    // ranges once. Starting and staying on a covered script does nothing.
    if (plan == active.load(std::memory_order_relaxed)) return;
    active.store(plan, std::memory_order_release);
    room_font_event(request(host.refresh) ? 1 : 3);
}
