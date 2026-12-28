#include <intrin.h>
#include <cmath>

extern "C" unsigned world_text_utf8(unsigned, const char *, unsigned, char *, unsigned, unsigned);
extern "C" void world_drawn(unsigned);

namespace world_text {
using Painter = int(__thiscall *)(void *, const float *, unsigned, const char *, int, int, int, float);
using Metrics = float *(__thiscall *)(void *, float *, const char *, int, int, float);
using Center = int(__thiscall *)(void *, const float *, int);
using Owner = int(__thiscall *)(void *, const float *);

// Shared with display/world.rs. The graph returns offsets in the current
// readable span. Keep only the verified entry and return addresses.
struct Path {
    uintptr_t draw, measure, context, lineReturn, labelReturn, bubbleReturn, boxedReturn, args;

    void relocate(uintptr_t base) {
        draw += base;
        measure += base;
        if (context) context += base;
        if (lineReturn) lineReturn += base;
        if (labelReturn) labelReturn += base;
        if (bubbleReturn) bubbleReturn += base;
        if (boxedReturn) boxedReturn += base;
    }

    unsigned owner(const void *caller) const {
        auto address = uintptr_t(caller);
        if (!address) return 0;
        if (args == 4 && address == labelReturn) return 8;
        return address == bubbleReturn || address == boxedReturn ? 4 : 0;
    }

    unsigned kind(const void *caller, unsigned scoped) const {
        auto address = uintptr_t(caller);
        if (!address) return 0;
        if (args != 4 && address == labelReturn) return 8;
        return address == lineReturn ? scoped : 0;
    }
};
static_assert(sizeof(Path) == 8 * sizeof(uintptr_t));
extern "C" unsigned world_graph(const unsigned char *, unsigned, Path *);

Painter paint;
Metrics measure;
Center center;
Owner renderOwner;
Path path{};
thread_local unsigned source = 0;

// The unified renderer also draws unrelated player information. Carry the
// owner for this invocation only, even when the host re-enters the renderer.
struct Scope {
    unsigned previous;
    explicit Scope(const void *caller) : previous(source) { source = path.owner(caller); }
    ~Scope() { source = previous; }
};
int __fastcall paintCentered(void *line, void *, const float *position, int shadow) {
    Scope scope(_ReturnAddress());
    return center(line, position, shadow);
}
int __fastcall paintOwner(void *item, void *, const float *position) {
    Scope scope(_ReturnAddress());
    return renderOwner(item, position);
}

int __fastcall paintText(void *font, void *, const float *position, unsigned color,
                         const char *text, int length, int tags, int shadow, float size) {
    const auto caller = _ReturnAddress();
    const unsigned kind = path.kind(caller, source);
    if (kind && font && position && text && length > 0 && length <= 4096 && tags == 1) {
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
                int result = paint(font, adjusted, color, replacement, int(count), tags, shadow, size);
                world_drawn(kind);
                return result;
            }
        }
    }
    return paint(font, position, color, text, length, tags, shadow, size);
}

unsigned resolve(HMODULE image, Path &result, unsigned &reason) {
    unsigned mask = 0;
    bool duplicate = false;
    bool valid = compat::forEachCode(image, [&](const unsigned char *start, unsigned length) {
        Path next{};
        unsigned status = world_graph(start, length, &next);
        if (!(status & 12)) {
            reason = std::max(reason, status);
            return;
        }
        if (mask) duplicate = true;
        next.relocate(uintptr_t(start));
        result = next;
        mask = status;
    });
    if (duplicate) reason = 16;
    return valid && !duplicate ? mask : 0;
}
} // namespace world_text

extern "C" unsigned world_text_layout(HMODULE module, world_text::Path *out) {
    unsigned reason = 0;
    return world_text::resolve(module, *out, reason);
}

static unsigned attachWorld(const compat::Candidate<world_text::Path> &found, unsigned *failure) {
    using namespace world_text;
    auto module = found.module;
    if (found.ambiguous) *failure = 16;
    if (!module) return 0;
    auto active = found.mask;
    path = found.layout;
    *failure = 0;
    measure = reinterpret_cast<Metrics>(path.measure);
    if (!room_attach(reinterpret_cast<void *>(path.draw), reinterpret_cast<void *>(paintText),
                     reinterpret_cast<void **>(&paint))) {
        FreeLibrary(module);
        *failure = 64;
        return 0;
    }
    // A legacy label draws directly. A busy bubble callback must leave
    // this route active. The shared renderer requires scope for both.
    if (path.context) {
        const bool shared = path.args == 4;
        void *callback = shared ? reinterpret_cast<void *>(paintOwner) : reinterpret_cast<void *>(paintCentered);
        auto original = shared ? reinterpret_cast<void **>(&renderOwner) : reinterpret_cast<void **>(&center);
        if (!room_attach(reinterpret_cast<void *>(path.context), callback, original)) {
            *failure = 128;
            return shared ? 0 : active & ~4u;
        }
    }
    return active;
}

// Fixture checks operate on copied addresses without invoking the client.
extern "C" bool world_check_owners(const world_text::Path *p) {
    auto ptr = [](uintptr_t a) { return reinterpret_cast<void *>(a); };
    const auto unrelated = ptr(p->measure);
    auto label = ptr(p->labelReturn);
    auto line = ptr(p->lineReturn);
    auto bubble = ptr(p->bubbleReturn);
    if (p->kind(unrelated, 8) || p->kind(unrelated, 4) || p->kind(line, 0) || p->owner(unrelated))
        return false;
    if (p->args == 4) {
        if (p->kind(label, 0) || p->kind(line, p->owner(label)) != 8) return false;
    } else if (p->kind(label, 0) != 8 || p->owner(label)) return false;
    return p->kind(line, p->owner(bubble)) == 4 &&
           (!p->boxedReturn || p->kind(line, p->owner(ptr(p->boxedReturn))) == 4);
}
