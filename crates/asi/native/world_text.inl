#include <intrin.h>
#include <cmath>

extern "C" void world_event(unsigned);
extern "C" unsigned world_text_utf8(unsigned, const char *, unsigned, char *, unsigned, unsigned);

namespace world_text {
enum Site { Draw, Measure, LabelPool, CenteredLine, Bubble, BoxedBubble, Count };
constexpr room::Method patterns[Count] = {
    {29, 0x9eb97ebd5d6a270aULL, {5}},
    {30, 0xe6ff48f72f7f39ULL, {~0u}},
    {23, 0x5717e5e71d509fc1ULL, {~0u}},
    {28, 0xc7ea626c15036652ULL, {18}},
    {22, 0x63b99160db0a2af2ULL, {16}},
    {24, 0x99732d92ad1f3f1eULL, {18}},
};

using Layout = room::Sites<Count>;
using Painter = int(__thiscall *)(void *, const float *, unsigned, const char *, int, int, int, float);
using Metrics = float *(__thiscall *)(void *, float *, const char *, int, int, float);
using Center = int(__thiscall *)(void *, const float *, int);
Painter paint;
Metrics measure;
Center center;
const void *labelReturn, *centerReturn, *bubbleReturn, *boxedReturn;
thread_local bool insideBubble = false;

// Only inspect readable code within the same committed region as the matched entry.
const void *afterCall(void *entry, unsigned offset, void *target, unsigned retOffset, unsigned pop) {
    auto code = static_cast<const unsigned char *>(entry);
    MEMORY_BASIC_INFORMATION region{};
    if (!code || !target || !VirtualQuery(code, &region, sizeof(region)) ||
        region.State != MEM_COMMIT || region.Protect & (PAGE_GUARD | PAGE_NOACCESS))
        return nullptr;
    auto end = static_cast<const unsigned char *>(region.BaseAddress) + region.RegionSize;
    if (size_t(end - code) < std::max(offset + 5, retOffset + 3) || code[offset] != 0xe8)
        return nullptr;
    int32_t displacement;
    memcpy(&displacement, code + offset + 1, sizeof(displacement));
    if (uintptr_t(code + offset + 5) + displacement != uintptr_t(target))
        return nullptr;
    if (pop ? (code[retOffset] != 0xc2 || code[retOffset + 1] != pop || code[retOffset + 2])
            : code[retOffset] != 0xc3)
        return nullptr;
    return code + offset + 5;
}

int __fastcall paintText(void *font, void *, const float *position, unsigned color,
                         const char *text, int length, int tags, int shadow, float size) {
    const auto caller = _ReturnAddress();
    const unsigned kind = caller == labelReturn ? 8 : insideBubble && caller == centerReturn ? 4 : 0;
    if (kind && font && position && text && length > 0 && length <= 4096 && tags == 1) {
        world_event(kind == 8 ? 1u << 10 : 1u << 11);
        char replacement[8192];
        const unsigned count = world_text_utf8(kind, text, unsigned(length), replacement,
                                                sizeof(replacement), color & 0xffffff);
        if (count) {
            float before[2]{}, after[2]{};
            measure(font, before, text, length, tags, size);
            measure(font, after, replacement, int(count), tags, size);
            if (std::isfinite(before[0]) && std::isfinite(after[0]) &&
                before[0] > 0 && after[0] > 0 && after[0] < 4096) {
                const float adjusted[] = {position[0] + std::floor(before[0] * .5f) -
                                          std::floor(after[0] * .5f), position[1]};
                world_event(kind == 8 ? 1u << 12 : 1u << 13);
                return paint(font, adjusted, color, replacement, int(count), tags, shadow, size);
            }
        }
    }
    return paint(font, position, color, text, length, tags, shadow, size);
}

int __fastcall paintCentered(void *line, void *, const float *position, int shadow) {
    auto caller = _ReturnAddress();
    const bool previous = insideBubble;
    insideBubble = caller == bubbleReturn || caller == boxedReturn;
    const int result = center(line, position, shadow);
    insideBubble = previous;
    return result;
}

unsigned routes(const Layout &layout) {
    auto m = layout.entry;
    auto has = [&](Site site) { return (layout.bits() & (1u << site)) != 0; };
    if (!has(Draw) || !has(Measure)) return 0;
    unsigned result = 0;
    if (has(LabelPool) && afterCall(m[LabelPool], 0xc3, m[Draw], 0xfb, 0))
        result |= 8;
    if (has(CenteredLine) && afterCall(m[CenteredLine], 0x59, m[Draw], 0x62, 8) &&
        ((has(Bubble) && afterCall(m[Bubble], 0x8e, m[CenteredLine], 0xb2, 12)) ||
         (has(BoxedBubble) && afterCall(m[BoxedBubble], 0x1a8, m[CenteredLine], 0x1c7, 12))))
        result |= 4;
    return result;
}
}

extern "C" unsigned world_text_start() {
    using namespace world_text;
    HMODULE modules[1024]{};
    DWORD bytes = 0;
    if (!EnumProcessModules(GetCurrentProcess(), modules, sizeof(modules), &bytes) || bytes > sizeof(modules))
        return 0;
    Layout found;
    HMODULE owner = nullptr;
    unsigned active = 0;
    for (unsigned i = 0; i < bytes / sizeof(HMODULE); ++i) {
        HMODULE candidate{};
        if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                                reinterpret_cast<LPCWSTR>(modules[i]), &candidate))
            continue;
        Layout layout;
        if (!room::findSites(candidate, layout, patterns) || !routes(layout)) {
            FreeLibrary(candidate);
            continue;
        }
        if (owner) {
            FreeLibrary(candidate);
            FreeLibrary(owner);
            return 0;
        }
        owner = candidate;
        found = layout;
        active = routes(found);
    }
    if (!owner) return 0;
    auto m = found.entry;
    measure = reinterpret_cast<Metrics>(m[Measure]);
    if (active & 8)
        labelReturn = afterCall(m[LabelPool], 0xc3, m[Draw], 0xfb, 0);
    if (!room_attach(m[Draw], reinterpret_cast<void *>(paintText), reinterpret_cast<void **>(&paint))) {
        FreeLibrary(owner);
        return 0;
    }
    if (active & 4) {
        centerReturn = afterCall(m[CenteredLine], 0x59, m[Draw], 0x62, 8);
        if (found.bits() & (1u << Bubble))
            bubbleReturn = afterCall(m[Bubble], 0x8e, m[CenteredLine], 0xb2, 12);
        if (found.bits() & (1u << BoxedBubble))
            boxedReturn = afterCall(m[BoxedBubble], 0x1a8, m[CenteredLine], 0x1c7, 12);
        if (!room_attach(m[CenteredLine], reinterpret_cast<void *>(paintCentered),
                         reinterpret_cast<void **>(&center)))
            active &= ~4u;
    }
    return active;
}
