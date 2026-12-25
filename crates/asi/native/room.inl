// Chat room presentation runs on the host UI thread. No network or log access.
#include <cstdint>
#include <psapi.h>
#pragma comment(lib, "psapi.lib")
extern "C" void world_room_probe(const char *, unsigned);
extern "C" unsigned chat_presentation(const char *, unsigned, char *, unsigned, unsigned);

extern "C" void room_original(const char *, unsigned, unsigned);
extern "C" void room_span(const char *text, unsigned length, unsigned color) {
    roomHover.item.original.append(text, length);
    roomHover.item.source.emplace_back(color, std::string(text, length));
}
namespace room {
struct Method {
    unsigned length;
    uint64_t digest;
    unsigned relocations[64];
};
constexpr Method methods[] = {
#include "chat_layout.inl"
};
template <unsigned Count> struct Sites {
    void *entry[Count]{};
    unsigned ambiguous = 0;
    unsigned bits() const {
        unsigned mask = 0;
        for (unsigned i = 0; i < Count; ++i)
            if (entry[i])
                mask |= 1u << i;
        return mask & ~ambiguous;
    }
};
using Layout = Sites<7>;
bool matches(const unsigned char *code, const Method &method) {
    auto next = std::begin(method.relocations);
    uint64_t digest = 14695981039346656037ULL;
    for (unsigned i = 0; i < method.length; ++i) {
        if (next != std::end(method.relocations) && i == *next) {
            for (int j = 0; j < 4; ++j)
                digest *= 1099511628211ULL;
            i += 3;
            ++next;
        } else
            digest = (digest ^ code[i]) * 1099511628211ULL;
    }
    return digest == method.digest;
}
template <unsigned Count>
bool findSites(HMODULE image, Sites<Count> &out, const Method (&patterns)[Count]) {
    auto base = reinterpret_cast<unsigned char *>(image);
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS *>(base + reinterpret_cast<IMAGE_DOS_HEADER *>(base)->e_lfanew);
    auto section = IMAGE_FIRST_SECTION(nt);
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; ++i, ++section) {
        if (!(section->Characteristics & IMAGE_SCN_MEM_EXECUTE) ||
            !(section->Characteristics & IMAGE_SCN_MEM_READ))
            continue;
        auto code = base + section->VirtualAddress;
        unsigned size = section->Misc.VirtualSize;
        if (size > nt->OptionalHeader.SizeOfImage ||
            section->VirtualAddress > nt->OptionalHeader.SizeOfImage - size)
            return false;
        unsigned readableEnd = 0;
        for (unsigned pos = 0; pos + 3 < size; pos += 16) {
            if (pos >= readableEnd) {
                MEMORY_BASIC_INFORMATION info{};
                if (!VirtualQuery(code + pos, &info, sizeof info))
                    break;
                readableEnd = unsigned(static_cast<unsigned char *>(info.BaseAddress) + info.RegionSize - code);
                if (info.State != MEM_COMMIT || (info.Protect & (PAGE_NOACCESS | PAGE_GUARD)) ||
                    (info.Protect & 255) == PAGE_EXECUTE) {
                    pos = readableEnd - 16;
                    continue;
                }
            }
            if (code[pos] != 0x55 || code[pos + 1] != 0x8b || code[pos + 2] != 0xec)
                continue;
            for (unsigned j = 0; j < Count; ++j) {
                if (patterns[j].length > std::min(size, readableEnd) - pos || !matches(code + pos, patterns[j]))
                    continue;
                if (out.entry[j])
                    out.ambiguous |= 1u << j;
                out.entry[j] = code + pos;
            }
        }
    }
    return out.bits() != 0;
}
bool identify(HMODULE image, Layout &out) { return findSites(image, out, methods); }
struct Text {
    union { char local[16]; const char *remote; };
    unsigned length, capacity;
    const char *data() const { return capacity < 16 ? local : remote; }
    bool valid() const { return length <= capacity && length <= 4096 && data() && !data()[length]; }
    // A non-owning temporary only for synchronous measure, draw and edit calls.
    static Text view(const char *s, unsigned n) {
        Text value{};
        value.length = n;
        value.capacity = std::max(15u, n);
        if (n < 16)
            memcpy(value.local, s, n);
        else
            value.remote = s;
        return value;
    }
};
struct Plain {
    void **type;
    unsigned char metadata[32];
    Text text;
    unsigned color;
    float width;
    unsigned reserved;
    void *begin, *end, *limit;
};
static_assert(sizeof(Text) == 24 && offsetof(Plain, text) == 36 && offsetof(Plain, begin) == 72);
using Draw = void(__thiscall *)(Plain *, float *);
using Measure = void(__thiscall *)(Plain *);
Draw draw;
Measure measure;
void *drawEntry, *measureEntry;
thread_local bool presenting = false;
static void __fastcall present(Plain *row, void *, float *position) {
    if (!presenting && row && row->type && row->type[1] == drawEntry && row->type[2] == measureEntry &&
        row->begin == row->end && position && row->text.valid() && row->text.length) {
        chat_event(1u << 27);
        world_room_probe(row->text.data(), row->text.length);
        char buffer[8193];
        unsigned count = chat_presentation(row->text.data(), row->text.length, buffer, sizeof buffer,
                                           row->color & 0xffffff);
        if (count && (count != row->text.length || memcmp(buffer, row->text.data(), count))) {
            Plain copy = *row;
            copy.text = Text::view(buffer, count);
            copy.width = -1.f;
            presenting = true;
            measure(&copy);
            if (copy.width > 0 && copy.width < 16384 && position[0] >= 0 && position[0] < 16384 &&
                position[1] >= 0 && position[1] < 16384) {
                auto bounds = RECT{LONG(position[0]), LONG(position[1]), LONG(position[0] + copy.width),
                                   LONG(position[1] + 18)};
                POINT point{};
                auto window = GetForegroundWindow();
                DWORD pid = 0;
                GetWindowThreadProcessId(window, &pid);
                if (pid == GetCurrentProcessId() && GetCursorPos(&point) &&
                    ScreenToClient(window, &point) && PtInRect(&bounds, point)) {
                    roomHover = {};
                    roomHover.bounds = bounds;
                    room_original(row->text.data(), row->text.length, row->color);
                }
            }
            draw(&copy, position);
            presenting = false;
            chat_event(1u << 28);
            return;
        }
    }
    draw(row, position);
}
} // namespace room


static constexpr unsigned roomCapabilities(unsigned methods) {
    unsigned result = (methods & 3) == 3 ? 1 : 0;
    if ((methods & 12) == 12) {
        result |= 2;
        if (methods & 16)
            result |= 4;
        if ((methods & 96) == 96)
            result |= 8;
    }
    return result;
}
extern "C" unsigned room_layout(HMODULE module, void **sites) {
    room::Layout layout{};
    if (!room::identify(module, layout))
        return 0;
    std::copy(std::begin(layout.entry), std::end(layout.entry), sites);
    return layout.bits();
}
static_assert(roomCapabilities(127) == 15);
static_assert(roomCapabilities(3) == 1);
static_assert(roomCapabilities(127 - 16) == 11);
static_assert(roomCapabilities(127 - 32) == 7);
static_assert(roomCapabilities(127 - 64) == 7);
static_assert(roomCapabilities(127 - 1) == 14);
extern "C" bool room_attach(void *, void *, void **);
namespace room {
using Widget = int(__cdecl *)(const char *, Text *, unsigned, void *, void *);
using Submit = void(__cdecl *)(unsigned char);
using Assign = Text *(__thiscall *)(Text *, const char *, unsigned);
using Set = int(__cdecl *)(void *, const Text *, unsigned char);
using Event = int(__cdecl *)(unsigned *);
Widget widget;
Submit submit;
Assign assign;
Set set;
Event event;
void *chatCallback;
thread_local Text *editor = nullptr;
thread_local ULONGLONG updated = 0;
thread_local unsigned char route = 0;
thread_local std::string edit, expected;
thread_local unsigned editEpoch;
thread_local bool insideChat = false, editAttempted = false;
static void acceptEdit(Text *value);
static void cancelEdit() {
    edit.clear();
    expected.clear();
    editAttempted = false;
}
static void finishEdit(Text *value) {
    if (editAttempted && value && value == editor && editEpoch == translation_epoch() &&
        value->valid() && value->length == edit.size() && !memcmp(value->data(), edit.data(), edit.size()))
        acceptEdit(value);
    cancelEdit();
}
static bool ready() {
    return editor && updated && GetTickCount64() - updated < 250;
}
static void forget() {
    editor = nullptr;
    updated = 0;
    cancelEdit();
}
static int __cdecl onWidget(const char *label, Text *value, unsigned flags, void *callback, void *context) {
    if (callback != chatCallback || !label || strcmp(label, "###input"))
        return widget(label, value, flags, callback, context);
    if (!edit.empty() && (value != editor || editEpoch != translation_epoch()))
        cancelEdit();
    insideChat = true;
    int result = widget(label, value, flags, callback, context);
    insideChat = false;
    auto f = current();
    if (f && f->mode && (f->flags & 272) == 256 && value && value->valid()) {
        finishEdit(value);
        editor = value;
        updated = GetTickCount64();
        chat_event(1u << 29);
    } else
        forget();
    return result;
}
static int __cdecl onEvent(unsigned *data) {
    int result = event(data);
    if (insideChat && !editAttempted && !edit.empty() && data && *data == 256) {
        auto buffer = reinterpret_cast<const char *>(data[5]);
        if (editEpoch == translation_epoch() && buffer && data[6] == expected.size() &&
            !memcmp(buffer, expected.data(), expected.size())) {
            auto value = Text::view(edit.c_str(), unsigned(edit.size()));
            editAttempted = true;
            set(data, &value, 0);
        } else {
            cancelEdit();
        }
    }
    return result;
}
}
