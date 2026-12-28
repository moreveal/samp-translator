// The room API uses two compiler layouts. One inlines the plain-row painter
// and keeps frame pointers, the other factors out the leaf and packs methods
// at byte boundaries. Check the actual fields, calling conventions and edges
// rather than requiring identical instruction streams or an exported symbol.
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
    Code paint = nullptr, measure = nullptr, childPaint = nullptr, childMeasure = nullptr;
    unsigned editor = 0;
    bool conflicting = false;

    void record(unsigned index, Code p) {
        if (sites.entry[index] && sites.entry[index] != p) sites.ambiguous |= 1u << index;
        sites.entry[index] = const_cast<unsigned char *>(p);
    }

    // Only the row owner exposes the child vector. Confirm virtual Draw and
    // Measure dispatch and follow the optional separate plain-text leaf.
    void rows(Span code, Code p) {
        if (at(p + 6, "\x56\x8b\xf1\x57\x8b\x46\x48") && code.contains(p, 450)) {
            if (!find(p + 13, 12, "\x3b\x46\x4c") || !find(p + 13, 32, "\xf3\x0f\x10\x46\x40"))
                return;
            auto loop = find(p, 396, "\x8b\x7e\x4c\x8b\x76\x48");
            if (!loop || !find(loop, 36, "\x8b\x40\x04") || !find(loop, 48, "\xff\x55\x08\xd8") ||
                !find(loop, 60, "\xc2\x04\0")) return;
            auto split = find(p, 40, "\xff\x75\x08\xe8");
            auto leaf = split ? code.target(split + 3) : p;
            if (!code.contains(leaf, 256)) return;
            auto plain = find(leaf, 220, "\x83\x7e\x38\x0f\x8d\x4e\x24");
            if (!plain || !at(plain + 12, "\xff\x76\x34\x51\xff\x76\x3c")) return;
            auto args = plain + 19;
            auto call = at(args, "\xff\x75\x08") ? args + 3 :
                        at(args, "\xff\x74\x24\x20") ? args + 4 : nullptr;
            if (!call || !code.target(call) || !at(call + 5, "\x83\xc4\x10") ||
                !find(call, 16, "\xc2\x04\0")) return;
            paint = code.target(call);
            record(0, p);
        }
        const bool compact = at(p + 8, "\x8b\x7e\x48\x3b\x7e\x4c");
        if ((compact || at(p + 10, "\x8b\x77\x48\x3b\x77\x4c")) && code.contains(p, 168)) {
            auto leaf = compact ? code.target(p + 16) : p;
            if (!code.contains(leaf, 96)) return;
            if (compact) {
                if (!find(p, 65, "\xff\x50\x08") || !find(p, 76, "\xf3\x0f\x11\x46\x40") ||
                    !find(leaf, 24, "\x8d\x57\x24\x83\x7a\x14\x0f")) return;
            } else if (!find(p, 120, "\x8b\x40\x08\xff\xd0") ||
                       !find(p, 140, "\xf3\x0f\x11\x47\x40") ||
                       !find(p, 30, "\x83\x7f\x38\x0f\x8d\x47\x24")) return;
            auto extent = find(leaf, 64, "\xc7\x04\x24\0\0\x80\xbf\x6a\0");
            auto args = extent ? find(extent, 20, "\x50\xe8") : nullptr;
            if (!args || !code.target(args + 1) || !at(args + 6, "\x83\xc4\x14\x8b\0\x89\x47\x40") ||
                !find(args + 14, 8, "\xc3")) return;
            measure = code.target(args + 1);
            record(1, p);
        }
    }

    void inlineText(Span code, Code p) {
        bool frame = *p == 0x55;
        auto body = p + (frame ? 3 : 0);
        if (at(body, "\x56\x8b\xf1\x83\x7e\x1c\x0f\x8d\x4e\x08\x76\x03\x8b\x4e\x08"
                     "\xff\x76\x18\x51\xff\x76\x04")) {
            auto args = body + 22;
            auto call = args + (frame ? 3 : 4);
            if ((frame ? at(args, "\xff\x75\x08") : at(args, "\xff\x74\x24\x14")) &&
                code.target(call) && at(call + 5, "\xd9\x46\x20\x83\xc4\x10\x5e") &&
                at(call + (frame ? 13 : 12), "\xc2\x04\0")) {
                childPaint = code.target(call);
                record(7, p);
            }
        }
        if (!frame || !code.contains(p, 112)) return;
        bool compact = at(p + 9, "\x8d\x57\x08\x83\x7a\x14\x0f");
        if (!compact && !at(p + 9, "\x8b\x4e\x18\x83\x7e\x1c\x0f\x8d\x46\x08")) return;
        auto args = find(p + 32, 30, "\x8d\x45\xf8\x50\xe8");
        if (args && code.target(args + 4) && find(args, 36, "\xd9\x81\x84\0\0\0\xd8\0") &&
            (compact ? find(args, 49, "\xf3\x0f\x11\x47\x20") : find(args, 49, "\xf3\x0f\x11\x46\x20")) &&
            find(args + 32, 20, "\xc3")) {
            childMeasure = code.target(args + 4);
            record(8, p);
        }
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
        if (bridge) record(2, widget);
        if (handler) record(3, callback);
        if (!history || !at(history + 9, "\x83\xc4\x0c")) return;
        auto set = code.target(history + 4);
        if (code.contains(set, 108) &&
            (at(set, "\x55\x8b\xec\x53\x56\x8b\x75\x08") ||
             at(set, "\x53\x55\x56\x8b\x74\x24\x10")) &&
            find(set, 32, "\x8b\x5e\x28\x8b\x7e\x2c") &&
            find(set, 56, "\x83\x78\x14\x0f") && find(set, 80, "\x6a\0\x50\x6a\0\x8b\xce\xe8") &&
            find(set + 50, 50, "\x89\x7e\x2c") && find(set + 80, 24, "\xc3"))
            record(4, set);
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
            find(assign, 80, "\xc2\x08\0")) record(6, assign);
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
            if (find(end, 64, "\xc3")) record(5, p);
        }
    }

    // If the compiler changes only one virtual method, its verified partner
    // still identifies the slot. Require the same font edge as the other
    // row type, the packed field accesses and the original stack contract.
    // The active vtable is checked again on every draw.
    static bool fieldAccess(Code p, unsigned n, unsigned opcode, unsigned offset) {
        for (unsigned i = 0; i + 3 <= n; ++i)
            if (p[i] == opcode && (p[i + 1] & 0xc0) == 0x40 && (p[i + 1] & 7) != 4 &&
                p[i + 2] == offset) return true;
        return false;
    }

    static bool compatible(Span code, Code p, bool child, bool draw, Code font) {
        if (!font || !code.contains(p, child ? 144 : 440)) return false;
        if (!at(p, "\x55\x8b\xec") && !(child && draw &&
            (at(p, "\x56\x8b\xf1") || at(p, "\x57\x8b\xf9") || at(p, "\x53\x8b\xd9")))) return false;
        if (!child && (!fieldAccess(p, 32, 0x8b, 72) || !fieldAccess(p, 32, 0x3b, 76))) return false;
        Code leaf = p;
        if (!child) {
            for (unsigned i = 12; i < 36; ++i) {
                if (auto q = code.target(p + i)) {
                    if (!code.contains(q, 296)) return false;
                    leaf = q;
                    break;
                }
            }
        }
        const unsigned text = child ? 8 : 36;
        const unsigned n = child ? 88 : draw ? 224 : 80;
        if (!fieldAccess(leaf, n, 0x8d, text)) return false;
        if (draw) {
            if (!fieldAccess(leaf, n, 0x83, text + 20) ||
                !fieldAccess(leaf, n, 0xff, text + 16) ||
                !fieldAccess(leaf, n, 0xff, child ? 4 : 60)) return false;
            if (!child && (!fieldAccess(p, 96, 0x10, 64) ||
                !fieldAccess(p, 384, 0x8b, 4) || !find(p, 400, "\xc2\x04\0"))) return false;
        } else {
            if ((!fieldAccess(leaf, n, 0x83, text + 20) && !fieldAccess(leaf, n, 0x83, 20)) ||
                !find(leaf, n, "\xc7\x04\x24\0\0\x80\xbf")) return false;
            if (!child && !fieldAccess(p, 156, 0x11, 64)) return false;
        }
        for (unsigned i = 0; i < n; ++i) {
            if (code.target(leaf + i) != font) continue;
            auto tail = leaf + i + 5;
            if (draw && find(tail, 24, "\x83\xc4\x10") && find(tail, 36, "\xc2\x04\0") &&
                (!child || fieldAccess(tail, 16, 0xd9, 32))) return true;
            if (!draw && find(tail, 24, "\x83\xc4\x14") && find(tail, 48, "\xc3") &&
                fieldAccess(tail, 40, child ? 0x11 : 0x89, child ? 32 : 64)) return true;
        }
        return false;
    }

    void recover(HMODULE image, Span code, unsigned loaded, unsigned preferred) {
        const auto mask = sites.bits();
        const auto row = mask & 3, child = (mask >> 7) & 3;
        if (!(row == 1 || row == 2 || child == 1 || child == 2)) return;
        const unsigned origin = preferred ? preferred : loaded;
        compat::forEachSpan<false>(image, [&](Code data, unsigned size) {
            for (unsigned j = 4; j + 8 <= size; j += 4) {
                auto d = reinterpret_cast<Code>(word(data + j) - origin + loaded);
                auto m = reinterpret_cast<Code>(word(data + j + 4) - origin + loaded);
                if (!code.contains(d, 1) || !code.contains(m, 1) ||
                    !code.contains(reinterpret_cast<Code>(word(data + j - 4) - origin + loaded), 1)) continue;
                if (row == 1 && d == sites.entry[0] && compatible(code, m, false, false, childMeasure))
                    record(1, m);
                if (row == 2 && m == sites.entry[1] && compatible(code, d, false, true, childPaint))
                    record(0, d);
                if (child == 1 && d == sites.entry[7] && compatible(code, m, true, false, measure))
                    record(8, m);
                if (child == 2 && m == sites.entry[8] && compatible(code, d, true, true, paint))
                    record(7, d);
            }
        });
    }
    void scan(Span code, unsigned loaded, unsigned preferred) {
        const auto n = unsigned(code.end - code.begin);
        for (unsigned i = 0; i + 25 <= n; ++i) {
            auto p = code.begin + i;
            if (*p == 0x68) input(code, p, loaded, preferred);
            if (i + 48 > n) continue;
            if (*p == 0x55 && p[1] == 0x8b && p[2] == 0xec) {
                rows(code, p);
                inlineText(code, p);
            } else if (*p == 0x56 && p[1] == 0x8b && p[2] == 0xf1)
                inlineText(code, p);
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
        room.recover(image, {p, p + length}, uintptr_t(image), preferred);
    })) return false;
    // A matching inline type must call the same text and metrics routines
    // as its parent. A mismatched optional child leaves plain rows available.
    if (room.paint && room.childPaint && room.paint != room.childPaint) out.ambiguous |= 1u << 7;
    if (room.measure && room.childMeasure && room.measure != room.childMeasure) out.ambiguous |= 1u << 8;
    if (room.conflicting) out.ambiguous |= 0x7c;
    return out.bits() != 0;
}
