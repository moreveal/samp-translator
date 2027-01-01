// Outgoing editor only. Incoming text uses the ImGui engine and the
// existing SA-MP history, even if this optional editor is unavailable.
namespace discovery {
using Code = const unsigned char *;
struct Span {
    Code begin, end;
    bool contains(Code p, unsigned n) const {
        return uintptr_t(p) >= uintptr_t(begin) && uintptr_t(p) <= uintptr_t(end) &&
               n <= uintptr_t(end) - uintptr_t(p);
    }
    Code target(Code call) const {
        if (!contains(call, 5) || *call != 0xe8) return nullptr;
        unsigned distance;
        memcpy(&distance, call + 1, 4);
        auto next = reinterpret_cast<Code>(uintptr_t(call) + 5 + distance);
        return contains(next, 1) ? next : nullptr;
    }
};

inline unsigned word(Code p) {
    unsigned value;
    memcpy(&value, p, sizeof(value));
    return value;
}
template<size_t N> bool at(Code p, const char (&pattern)[N]) {
    return !memcmp(p, pattern, N - 1);
}
template<size_t N> Code find(Code p, unsigned bytes, const char (&pattern)[N]) {
    for (unsigned i = 0; i + N - 1 <= bytes; ++i)
        if (p[i] == static_cast<unsigned char>(pattern[0]) && at(p + i, pattern)) return p + i;
    return nullptr;
}

struct Room {
    Layout &sites;
    unsigned editor = 0;
    bool conflicting = false;

    void record(unsigned index, Code p) {
        if (sites.entry[index] && sites.entry[index] != p) sites.ambiguous |= 1u << index;
        sites.entry[index] = const_cast<unsigned char *>(p);
    }

    // The widget's callback and Text* are passed together. Check the string
    // bridge and callback separately so a missing edit operation only
    // disables that operation. onWidget verifies the actual label and owner.
    void input(Span code, Code p, unsigned loaded, unsigned preferred) {
        if (p[5] != 0x68 || p[10] != 0x68 || p[15] != 0x68 || p[20] != 0xe8 ||
            (word(p + 6) & 0x180) != 0x180 || !word(p + 11)) return;
        auto widget = code.target(p + 20);
        auto callback = reinterpret_cast<Code>(word(p + 1));
        if (preferred && !code.contains(callback, 1))
            callback = reinterpret_cast<Code>(word(p + 1) - preferred + loaded);
        if (!code.contains(callback, 500) || !code.contains(widget, 80)) return;
        const bool bridge = at(widget, "\x55\x8b\xec") &&
            find(widget, 24, "\x8b\x4d\x0c") && find(widget, 32, "\x81\xca\0\0\x04\0") &&
            find(widget, 52, "\x8b\x41\x14") && find(widget, 52, "\x83\xf8\x0f") &&
            find(widget, 64, "\x52\x50\x51\xff\x75\x08\xe8") &&
            find(widget + 60, 16, "\x83\xc4\x18\x5e");
        auto history = find(callback, 390, "\xff\x34\x88\x56\xe8");
        auto always = find(callback, 112, "\x3d\0\x01\0\0");
        if (!always) always = find(callback, 112, "\x81\x3e\0\x01\0\0");
        // History snapshots use Buf and BufTextLen. A deferred refresh must
        // read the very same string the widget was given.
        auto buffer = find(callback, 240, "\xff\x76\x18\x8d\x4d");
        const auto value = word(p + 11);
        bool refresh = false;
        if (always) {
            for (unsigned j = 0; j < 56; ++j) {
                if ((always[j] == 0x68 || always[j] == 0xb8) && word(always + j + 1) == value)
                    refresh = true;
            }
        }
        const bool handler = history && refresh && at(callback, "\x55\x8b\xec") &&
            buffer && at(buffer + 6, "\xff\x76\x14") &&
            (find(callback, 200, "\x3d\x80\0\0\0") || find(callback, 200, "\x81\x3e\x80\0\0\0"));
        if (!bridge && !handler) return;
        if (editor && editor != value) conflicting = true;
        editor = value;
        if (bridge) record(0, widget);
        if (handler) record(1, callback);
        if (!history || !at(history + 9, "\x83\xc4\x0c")) return;
        auto set = code.target(history + 4);
        if (code.contains(set, 108) &&
            (at(set, "\x55\x8b\xec\x53\x56\x8b\x75\x08") ||
             at(set, "\x53\x55\x56\x8b\x74\x24\x10")) &&
            find(set, 32, "\x8b\x5e\x28\x8b\x7e\x2c") &&
            find(set, 56, "\x83\x78\x14\x0f") && find(set, 80, "\x6a\0\x50\x6a\0\x8b\xce\xe8") &&
            find(set + 50, 50, "\x89\x7e\x2c") && find(set + 80, 24, "\xc3"))
            record(2, set);
    }

    // Distinguish assign from append via the replace branch of the same
    // editor setter. The length, small-string capacity and terminator must
    // all match Text before this method is ever called.
    void assignment(Span code, Code p) {
        if (word(p + 1) != editor || !at(p + 5, "\xff\x75\x0c\xff\x75\x08\x74")) return;
        if (!code.contains(p, 13 + p[12] + 5)) return;
        auto assign = code.target(p + 13 + p[12]);
        if (code.contains(assign, 80) && at(assign, "\x55\x8b\xec") &&
            find(assign, 16, "\x8b\x7d\x0c") &&
            (find(assign, 22, "\x3b\x7e\x14") || find(assign, 22, "\x8b\x5e\x14\x3b\xfb")) &&
            find(assign, 48, "\x57\xff\x75\x08\x89\x7e\x10") &&
            (find(assign, 62, "\xc6\x04\x38\0") || find(assign, 62, "\xc6\x04\x3b\0")) &&
            find(assign, 80, "\xc2\x08\0")) record(4, assign);
    }

    // Submit reads length, passes the route argument and clears that same
    // editor's length and data. The command dispatch body may change size.
    void submission(Span code, Code p) {
        const bool compact = p[0] == 0x6a && p[2] == 0xb8 && p[7] == 0xe8;
        if (!compact && !at(p, "\x55\x8b\xec\x6a\xff\x68")) return;
        auto len = p + (compact ? 12 : 40);
        if (!at(len, "\x83\x3d") || word(len + 2) != editor + 16 || len[6] != 0 ||
            !at(len + 7, "\x0f\x84") || !find(len + 13, 30, "\xff\x75\x08\xe8")) return;
        auto end = reinterpret_cast<Code>(uintptr_t(len) + 13 + word(len + 9));
        if (!code.contains(end, 64) || uintptr_t(end) - uintptr_t(len) < 80 ||
            uintptr_t(end) - uintptr_t(len) > 1024) return;
        auto clear = find(end - 48, 48, "\x83\x3d");
        if (!clear || clear > end - 24 || word(clear + 2) != editor + 20 || clear[6] != 15) return;
        auto write = compact ? clear + 7 : clear + 12;
        auto data = compact ? write + 6 : write + 10;
        if (!code.contains(data, 10) || word(write + 2) != editor + 16 || word(data + 3) != editor) return;
        if (compact ? (at(write, "\x89\x1d") && at(data, "\x0f\x47\x35") && at(data + 7, "\x88\x1e"))
                    : (at(write, "\xc7\x05") && !word(write + 6) && at(data, "\x0f\x47\x05") &&
                       at(data + 7, "\xc6\0\0"))) {
            if (find(end, 64, "\xc3")) record(3, p);
        }
    }

    void scan(Span code, unsigned loaded, unsigned preferred) {
        const auto n = unsigned(code.end - code.begin);
        for (unsigned i = 0; i + 25 <= n; ++i) {
            auto p = code.begin + i;
            if (*p == 0x68) input(code, p, loaded, preferred);
        }
        if (!editor || conflicting) return;
        for (unsigned i = 0; i + 88 <= n; ++i) {
            auto p = code.begin + i;
            if (*p == 0xb9) assignment(code, p);
            if (*p == 0x55 || *p == 0x6a) submission(code, p);
        }
    }
};
}

bool identify(HMODULE image, Layout &out) {
    discovery::Room room{out};
    MEMORY_BASIC_INFORMATION memory{};
    if (!VirtualQuery(image, &memory, sizeof(memory))) return false;
    if (!compat::forEachCode(image, [&](const unsigned char *p, unsigned length) {
        auto dos = reinterpret_cast<const IMAGE_DOS_HEADER *>(image);
        auto nt = reinterpret_cast<const IMAGE_NT_HEADERS *>(reinterpret_cast<uintptr_t>(image) + dos->e_lfanew);
        // Only a private fixture copy can still contain unrelocated addresses.
        const auto preferred = memory.Type == MEM_PRIVATE ? nt->OptionalHeader.ImageBase : 0;
        room.scan({p, p + length}, uintptr_t(image), preferred);
    })) return false;
    if (room.conflicting) out.ambiguous |= 0x1f;
    return out.bits() != 0;
}
