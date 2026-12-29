#pragma once
#include <psapi.h>
#include <cstdint>
#include <cstring>
#pragma comment(lib, "psapi.lib")

// All native renderer adapters validate the loaded image before inspecting
// their own layouts. No module name, export or build identifier is required.
namespace compat {
struct Image {
    unsigned char *base;
    unsigned size;
    const IMAGE_SECTION_HEADER *sections = nullptr;
    unsigned count = 0;

    bool open() {
        __try {
            return base && (!size || size >= 2) && !std::memcmp(base, "MZ", 2) && mappedHeaders();
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            return false;
        }
    }

    // For an already identified client the DOS stub is not part of the
    // renderer contract. Call inside an exception boundary like open().
    bool mappedHeaders() {
        if (!base || (size && size < sizeof(IMAGE_DOS_HEADER))) return false;
        const unsigned offset = reinterpret_cast<const IMAGE_DOS_HEADER *>(base)->e_lfanew;
        if (offset < sizeof(IMAGE_DOS_HEADER) || offset > 0x100000 ||
            (size && size < offset + sizeof(IMAGE_NT_HEADERS32))) return false;
        const auto nt = reinterpret_cast<const IMAGE_NT_HEADERS32 *>(base + offset);
        if (nt->Signature != IMAGE_NT_SIGNATURE || nt->FileHeader.Machine != IMAGE_FILE_MACHINE_I386 ||
            nt->FileHeader.SizeOfOptionalHeader < sizeof(IMAGE_OPTIONAL_HEADER32) ||
            nt->OptionalHeader.Magic != IMAGE_NT_OPTIONAL_HDR32_MAGIC) return false;
        const auto span = nt->OptionalHeader.SizeOfImage;
        if ((size && span > size) || !span || span > UINTPTR_MAX - uintptr_t(base)) return false;
        size = span;
        count = nt->FileHeader.NumberOfSections;
        unsigned end = offset + 24 + nt->FileHeader.SizeOfOptionalHeader;
        if (!count || count > 96 || end + count * sizeof(IMAGE_SECTION_HEADER) > size) return false;
        sections = reinterpret_cast<const IMAGE_SECTION_HEADER *>(base + end);
        end += count * sizeof(IMAGE_SECTION_HEADER);
        for (unsigned i = 0; i < count; ++i) {
            const auto &s = sections[i];
            if (s.VirtualAddress < end || s.VirtualAddress > size ||
                s.Misc.VirtualSize > size - s.VirtualAddress) return false;
            end = s.VirtualAddress + s.Misc.VirtualSize;
        }
        return true;
    }

    bool contains(void *p, unsigned length, DWORD flag) const {
        const auto offset = uintptr_t(p) - uintptr_t(base);
        for (unsigned i = 0; i < count; ++i) {
            const auto &s = sections[i];
            const unsigned pos = offset - s.VirtualAddress;
            if ((s.Characteristics & flag) && pos < s.Misc.VirtualSize && length <= s.Misc.VirtualSize - pos)
                return true;
        }
        return false;
    }

};

// Runtime modules and non-executable test images use the same section table.
// Adjacent readable pages can have different protections. Join them, and
// never try to match through a guard page or discarded range.
template<bool executable, class Visitor> bool forEachSpan(HMODULE image, Visitor visit) {
    Image view{reinterpret_cast<unsigned char *>(image), 0};
    if (!view.open()) return false;
    auto base = view.base;
    auto section = view.sections;
    for (unsigned i = 0; i < view.count; ++i, ++section) {
        const auto flags = section->Characteristics;
        if (!(flags & IMAGE_SCN_MEM_READ) || bool(flags & IMAGE_SCN_MEM_EXECUTE) != executable ||
            (!executable && (flags & (IMAGE_SCN_MEM_WRITE | IMAGE_SCN_MEM_DISCARDABLE)))) continue;
        const auto start = section->VirtualAddress, length = section->Misc.VirtualSize;
        auto code = base + start;
        unsigned readable = 0;
        for (unsigned pos = 0; pos < length;) {
            MEMORY_BASIC_INFORMATION info{};
            if (!VirtualQuery(code + pos, &info, sizeof(info))) return false;
            const auto used = uintptr_t(code + pos) - uintptr_t(info.BaseAddress);
            if (used >= info.RegionSize) return false;
            const auto part = std::min<unsigned>(length - pos, info.RegionSize - used);
            if (info.State != MEM_COMMIT || (info.Protect & (PAGE_NOACCESS | PAGE_GUARD)) ||
                (info.Protect & 255) == PAGE_EXECUTE) {
                if (pos > readable) visit(code + readable, pos - readable);
                readable = pos + part;
            }
            pos += part;
        }
        if (readable < length) visit(code + readable, length - readable);
    }
    return true;
}
template<class Visitor> bool forEachCode(HMODULE image, Visitor visit) {
    return forEachSpan<true>(image, visit);
}

// Keep candidates resident during discovery. Commit callbacks only after
// all modules have been considered. Ambiguity is local to one adapter.
template<class Layout> struct Candidate {
    Layout layout{};
    HMODULE module = nullptr;
    unsigned mask = 0;
    bool ambiguous = false;

    void offer(HMODULE image, const Layout &next, unsigned flags) {
        if (!flags || ambiguous) return;
        if (module) {
            FreeLibrary(module);
            module = nullptr;
            mask = 0;
            ambiguous = true;
            return;
        }
        if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                               reinterpret_cast<LPCWSTR>(image), &module)) {
            ambiguous = true;
            return;
        }
        layout = next;
        mask = flags;
    }
};

template<class Visitor> bool modules(Visitor visit) {
    HMODULE images[1024]{};
    DWORD bytes = 0;
    if (!EnumProcessModules(GetCurrentProcess(), images, sizeof(images), &bytes) ||
        bytes > sizeof(images)) return false;
    for (unsigned i = 0; i < bytes / sizeof(HMODULE); ++i) {
        HMODULE current{};
        if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                                reinterpret_cast<LPCWSTR>(images[i]), &current)) continue;
        visit(current);
        FreeLibrary(current);
    }
    return true;
}
} // namespace compat
