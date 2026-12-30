// Included in namespace room. Only inspect the verified chat owner.
// The host uses 32-bit ImWchar for its range pairs.
namespace atlas {
using namespace discovery;
struct Layout {
    Code getter = nullptr;
    const unsigned *ranges = nullptr;
    volatile char *refresh = nullptr;
    unsigned count = 0;
    std::array<Code, 8> callers{};
    Code pair = nullptr;
    const unsigned *selection = nullptr;
};

// The decoder proves the call graph and ABI. Resolve absolute operands
// separately for loaded images and inert copies at their preferred base.
extern "C" bool room_find_fonts(Code, unsigned, uintptr_t *);

bool identify(HMODULE module, Layout &out) {
    compat::Image image{reinterpret_cast<unsigned char *>(module), 0};
    MEMORY_BASIC_INFORMATION memory{};
    if (!image.open() || !VirtualQuery(module, &memory, sizeof memory)) return false;
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS *>(image.base +
        reinterpret_cast<const IMAGE_DOS_HEADER *>(image.base)->e_lfanew);
    auto origin = memory.Type == MEM_PRIVATE ? nt->OptionalHeader.ImageBase : uintptr_t(module);
    auto address = [&](uintptr_t operand) -> unsigned char * {
        auto offset = operand - origin;
        return offset < image.size ? image.base + offset : nullptr;
    };
    auto writable = [&](unsigned char *p, unsigned size) {
        return p && !(uintptr_t(p) % size) && image.contains(p, size, IMAGE_SCN_MEM_WRITE) &&
               !image.contains(p, size, IMAGE_SCN_MEM_EXECUTE) &&
               VirtualQuery(p, &memory, sizeof memory) && memory.State == MEM_COMMIT &&
               !(memory.Protect & PAGE_GUARD) &&
               (memory.Protect & (PAGE_READWRITE | PAGE_WRITECOPY));
    };
    bool ambiguous = false;
    if (!compat::forEachCode(module, [&](Code start, unsigned length) {
        uintptr_t sites[9]{};
        if (!room_find_fonts(start, length, sites)) return;
        auto table = address(sites[1]);
        auto request = address(sites[2]);
        if (!table || uintptr_t(table) % 4 || !writable(request, 1)) return;
        unsigned n = 0;
        if (!compat::forEachSpan<false>(module, [&](Code data, unsigned size) {
            Span constants{data, data + size};
            if (!constants.contains(table, 20) || word(table) != 32 || word(table + 4) < 255)
                return;
            unsigned previous = 0;
            bool cyrillic = false;
            for (unsigned j = 0; j < 64; j += 2) {
                auto p = table + j * 4;
                if (!constants.contains(p, 4)) return;
                auto lo = word(p);
                if (!lo) { if (cyrillic) n = j; return; }
                if (!constants.contains(p, 8) || lo <= previous || word(p+4) < lo ||
                    word(p+4) > 0x10ffff) return;
                previous = word(p+4);
                cyrillic |= lo <= 0x400 && previous >= 0x4ff;
            }
        }) || !n) return;
        if (out.getter) { ambiguous = true; return; }
        out.getter = reinterpret_cast<Code>(sites[0]);
        out.ranges = reinterpret_cast<const unsigned *>(table);
        out.count = n;
        out.refresh = reinterpret_cast<volatile char *>(request);
        for (unsigned i = 0; i < 4; ++i)
            out.callers[i] = reinterpret_cast<Code>(sites[4+i]);
        auto index = address(sites[3]);
        if (sites[3] && writable(index, 4)) {
            out.pair = reinterpret_cast<Code>(sites[8]);
            out.selection = reinterpret_cast<const unsigned *>(index);
        }
    })) return false;
    return out.getter && !ambiguous;
}
} // namespace atlas
