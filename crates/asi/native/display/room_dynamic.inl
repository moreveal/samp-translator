// Included inside room::atlas. A texture-managed atlas bakes on demand.
// Keep the original face untouched, including any bakes already cached
// for other windows. Register a separate composite only on a real miss.
namespace dynamic {
struct Face;
struct Config {
    char name[40];
    const void *data;
    int size;
    unsigned char owned, merge, snapX, snapY;
    signed char horizontal, vertical;
    unsigned short ellipsis;
    float pixels;
    const unsigned short *ranges, *exclude;
    float x, y, minimum, maximum, extra;
    unsigned index, loaderFlags;
    float multiply, density;
    unsigned flags;
    Face *destination;
    void *loader, *loaderData;
};
template<class T> struct Vector {
    int count, capacity;
    T *data;
    bool valid() const { return count > 0 && count <= capacity && capacity <= 4096 && data; }
};
struct Atlas {
    unsigned char prefix[64];
    unsigned char locked, textures, built, colors;
    float uv[4];
    Vector<Face *> fonts;
    Vector<Config> sources;
};
struct Face {
    void *baked;
    Atlas *atlas;
    unsigned flags;
    float density;
    unsigned id;
    float pixels;
    Vector<Config *> sources;
};
static_assert(sizeof(Config) == 120 && offsetof(Config, owned) == 48 &&
              offsetof(Config, destination) == 108 && offsetof(Face, sources) == 24 &&
              offsetof(Atlas, fonts) == 84 && offsetof(Atlas, sources) == 96);

using Push = void (__cdecl *)(Face *, float);
using IO = const unsigned char *(__cdecl *)();
using Add = Face *(__thiscall *)(Atlas *, const Config *);
using Remove = void (__thiscall *)(Atlas *, Face *);
using Contains = bool (__thiscall *)(Face *, unsigned short);
struct Api {
    IO io;
    Add add;
    Remove remove;
    Contains contains;
    void *panel;
    unsigned offset;
};
Api api{};
Push push = nullptr;
std::atomic<const Blob *> supplement{};

bool valid(Atlas *atlas, Face *face) {
    __try {
        if (!atlas || !face || atlas->locked || atlas->textures != 1 ||
            !atlas->fonts.valid() || !atlas->sources.valid()) return false;
        auto &fonts = atlas->fonts;
        if (std::find(fonts.data, fonts.data + fonts.count, face) == fonts.data + fonts.count ||
            face->atlas != atlas || !face->sources.valid() || face->sources.count > 16 ||
            !(face->pixels >= 0 && face->pixels <= 1024)) return false;
        auto &all = atlas->sources;
        for (int i = 0; i < face->sources.count; ++i) {
            auto src = face->sources.data[i];
            auto offset = uintptr_t(src) - uintptr_t(all.data);
            if (offset >= sizeof(Config)*all.count || offset % sizeof(Config) ||
                src->destination != face || src->merge != (i != 0) || src->owned != 1 ||
                !src->data || src->size < 12 || src->size > 48*1024*1024 ||
                !(src->density > 0 && src->density <= 32)) return false;
        }
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) { return false; }
}

struct Slot {
    Atlas *atlas = nullptr;
    Face *source = nullptr, *copy = nullptr;
    const Blob *extra = nullptr;
    const void *original = nullptr, *last = nullptr;
    unsigned sourceId = 0, copyId = 0;
    int count = 0;
    bool requested = false, failed = false;

    bool owns(Atlas *a) const {
        return a == atlas && copy && valid(a, copy) && copy->id == copyId &&
               copy->sources.count == count + 1 && copy->sources.data[count]->data == last;
    }
    bool matches(Atlas *a, Face *face, const Blob *blob) const {
        return atlas == a && source == face && sourceId == face->id && count == face->sources.count &&
               original == face->sources.data[0]->data && extra == blob && (!copy || owns(a));
    }

    Face *build(const Api &ops) {
        // AddFont can relocate every config. Take values before the first
        // registration. The host duplicates borrowed bytes and owns the
        // destinations, loader state and all bakes of the new composite.
        Config sources[16]{};
        for (int i = 0; i < count; ++i) {
            auto &cfg = sources[i];
            cfg = *source->sources.data[i];
            cfg.destination = nullptr;
            cfg.loaderData = nullptr;
            cfg.owned = false;
            cfg.ranges = nullptr;
        }
        auto result = ops.add(atlas, sources);
        if (!result) return nullptr;
        for (int i = 1; i < count; ++i) {
            if (ops.add(atlas, sources+i) != result) {
                ops.remove(atlas, result);
                return nullptr;
            }
        }
        // Some implementations always merge into Fonts.back(). Never
        // ask them to target a pre-existing, non-final font.
        Config cfg{};
        cfg.merge = true;
        cfg.data = extra->data;
        cfg.size = int(extra->size);
        cfg.pixels = source->pixels;
        cfg.maximum = FLT_MAX;
        cfg.multiply = cfg.density = 1.f;
        if (ops.add(atlas, &cfg) != result || !valid(atlas, result) ||
            result->sources.count != count+1) {
            ops.remove(atlas, result);
            return nullptr;
        }
        copyId = result->id;
        last = result->sources.data[count]->data;
        return result;
    }

    Face *select(const Api &ops, Atlas *a, Face *face, Face *current, const Blob *blob) {
        if (!valid(a, face)) return face;
        if (!matches(a, face, blob)) {
            if (owns(a)) {
                if (current == copy) return face;
                ops.remove(a, copy);
            }
            *this = {};
            atlas = a;
            source = face;
            extra = blob;
            original = face->sources.data[0]->data;
            sourceId = face->id;
            count = face->sources.count;
        }
        if (requested && !failed && !copy && extra) {
            copy = build(ops);
            failed = !copy;
            room_font_event(copy ? 8 : 5);
        }
        return copy ? copy : face;
    }
};
Slot chat{}, panel{};
thread_local Slot *active = nullptr;
thread_local void *candidate = nullptr, *chatSite = nullptr;
thread_local Face *pushed = nullptr;

Face *current(const unsigned char *io) {
    return *reinterpret_cast<Face *const *>(io + api.offset);
}

void __cdecl onPush(Face *face, float size) {
    auto site = _ReturnAddress();
    active = nullptr;
    candidate = site;
    pushed = face;
    if (site == chatSite || site == api.panel) {
        auto io = api.io();
        if (io && (*reinterpret_cast<const unsigned *>(io + 4) & 16)) {
            auto atlas = *reinterpret_cast<Atlas *const *>(io + 44);
            auto extra = supplement.load(std::memory_order_acquire);
            if (valid(atlas, face)) {
                auto &slot = site == chatSite || chat.matches(atlas, face, extra) ? chat : panel;
                face = slot.select(api, atlas, face, current(io), extra);
                if (face == (slot.copy ? slot.copy : slot.source)) active = &slot;
            }
        }
    }
    push(face, size);
}

bool prepare(Slot &slot, const Api &ops, Face *face, char *text, int capacity) {
    using fallback::Coverage;
    auto query = [&](unsigned c) {
        return c <= 0xffff && ops.contains(face, static_cast<unsigned short>(c))
            ? Coverage::Present : Coverage::Missing;
    };
    if (slot.copy || slot.failed || !slot.extra) {
        fallback::adapt(text, capacity, query);
        return true;
    }
    // A miss requests an additional source for the next PushFont. Never
    // change the active font between measuring and painting the text.
    for (auto p = text; *p;) {
        if (static_cast<unsigned char>(*p) < 128) { ++p; continue; }
        unsigned c = 0;
        int n = ImTextCharFromUtf8(&c, p, nullptr);
        if (!n) return false;
        if (c <= 0xffff && query(c) == Coverage::Missing) {
            if (!slot.requested) room_font_event(9);
            slot.requested = true;
            return false;
        }
        p += n;
    }
    return true;
}

bool apply(char *text, int capacity) {
    auto io = api.io();
    if (!active) {
        // Called only for a complete history match or a verified label.
        // A PushFont on a shared list is not by itself a room binding.
        if (io && candidate && candidate != api.panel && pushed && current(io) == pushed)
            chatSite = candidate;
        return true;
    }
    auto face = active->copy ? active->copy : active->source;
    if (!io || current(io) != face) return true;
    return prepare(*active, api, face, text, capacity);
}

void attach(const engine::Layout &layout) {
    if (!layout.push || !layout.io || !layout.add || !layout.remove || !layout.contains ||
        !layout.fontOffset) { installed = 1; return; }
    api = {reinterpret_cast<IO>(layout.io), reinterpret_cast<Add>(layout.add),
           reinterpret_cast<Remove>(layout.remove), reinterpret_cast<Contains>(layout.contains),
           layout.panel, layout.fontOffset};
    if (!room_attach(layout.push, reinterpret_cast<void *>(onPush), reinterpret_cast<void **>(&push))) {
        installed = 2;
        return;
    }
    fallback::dynamic.store(apply, std::memory_order_release);
    installed = 5;
}
} // namespace dynamic
