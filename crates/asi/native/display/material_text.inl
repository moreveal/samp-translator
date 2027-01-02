#include "../compat.h"
// SA-MP renders object material text to a texture once. The font has no object
// identity, and a device-wide SetTexture hook has no source or owner. The
// client's material selection branch still has both. Observe only that branch,
// and retain its target size. A managed Unicode source can be prepared
// before the first sample. The client's ANSI factory runs only outside a scene.
extern "C" bool room_attach(void *, void *, void **);
extern "C" unsigned material_epoch();
extern "C" unsigned material_source(const char *, unsigned, char *, unsigned, unsigned);
extern "C" void material_event(unsigned);
extern "C" unsigned material_translate(const char *, unsigned, char *, unsigned, unsigned);

namespace material_text {
using Byte = unsigned char;
using Texture = IDirect3DTexture9;
using Background = IDirect3DBaseTexture9;
using Create = Texture *(__thiscall *)(void *, const char *, const char *, Byte, int, int,
                                        DWORD, DWORD, bool, Byte);
using Translate = unsigned(__cdecl *)(const char *, unsigned, char *, unsigned, unsigned);
using Method = void(__thiscall *)(void *);
using Bind = HRESULT(WINAPI *)(void *, DWORD, Background *);
using Present = HRESULT(WINAPI *)(IDirect3DDevice9 *, const RECT *, const RECT *, HWND, const RGNDATA *);
constexpr unsigned maxText = 2048;

struct Sign {
    char font[65];
    unsigned length;
    int width, height;
    DWORD color, background;
    Byte size, bold, align;
    char text[maxText + 1];

    bool same(const Sign &s) const {
        return length == s.length && size == s.size && bold == s.bold && align == s.align &&
               width == s.width && height == s.height && color == s.color && background == s.background &&
               !std::strcmp(font, s.font) && !std::memcmp(text, s.text, length);
    }
};

// Read the packed CObject during this draw only. The background pointer is
// the client's lookup key. It must identify exactly one live text material.
bool snapshot(const void *object, Background *background, Sign &s) {
    if (!object || !background) return false;
    __try {
        unsigned index = 16;
        for (unsigned i = 0; i < 16; ++i) {
            if (field<Background *>(object, 0x110b + i * 4) != background) continue;
            if (index != 16) return false;
            index = i;
        }
        if (index == 16 || field<int>(object, 0x2db + 4 * index) != 2 ||
            field<int>(object, 0x31b + 4 * index) != 1 ||
            !field<void *>(object, 0x217 + 4 * index) ||
            !field<Texture *>(object, 0x114b + 4 * index)) return false;
        // The setter writes the slot byte at (index + 4) * 215. It lies
        // one byte into the packed record in all six reference images.
        const auto info = static_cast<const Byte *>(object) + 0x35b + 215 * index;
        const auto raw = field<const char *>(object, 0x10cb + 4 * index);
        if (!raw || info[1] != index) return false;
        const unsigned size = info[138];
        constexpr int dimensions[][2] = {
            {32,32}, {64,32}, {64,64}, {128,32}, {128,64}, {128,128}, {256,32},
            {256,64}, {256,128}, {256,256}, {512,64}, {512,128}, {512,256}, {512,512}
        };
        if (size < 10 || size > 140 || size % 10) return false;
        s.width = dimensions[size / 10 - 1][0];
        s.height = dimensions[size / 10 - 1][1];
        s.size = info[204];
        s.bold = info[205];
        s.color = field<DWORD>(info, 206);
        s.background = field<DWORD>(info, 210);
        s.align = info[214];
        if (!s.size || s.bold > 1 || s.align > 2) return false;
        std::memcpy(s.font, info + 139, sizeof(s.font));
        if (!s.font[0] || !std::memchr(s.font, 0, sizeof(s.font))) return false;
        s.length = unsigned(strnlen_s(raw, maxText + 1));
        if (!s.length || s.length > maxText) return false;
        std::memcpy(s.text, raw, s.length + 1);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

// Create uses the ANSI font entry point and a fixed-size render target.
// Measure before drawing and reject missing glyphs. Never enlarge a sign.
Byte fit(const Sign &s, const char *text, int length) {
    wchar_t wideText[maxText];
    int count = MultiByteToWideChar(CP_ACP, MB_ERR_INVALID_CHARS, text, length, wideText, maxText);
    if (!count) return 0;
    HDC dc = CreateCompatibleDC(nullptr);
    if (!dc) return 0;
    int height = s.size;
    Byte chosen = 0;
    for (unsigned attempt = 0; attempt < 4; ++attempt) {
        auto font = CreateFontA(height, 0, 0, 0, s.bold ? FW_BOLD : FW_NORMAL, FALSE, FALSE, FALSE,
                                DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
                                DEFAULT_QUALITY, DEFAULT_PITCH, s.font);
        if (!font) break;
        HGDIOBJ previous = SelectObject(dc, font);
        RECT rect{};
        bool ok = previous && DrawTextW(dc, wideText, count, &rect, DT_CALCRECT | DT_NOPREFIX) > 0;
        if (ok && rect.right <= s.width && rect.bottom <= s.height) {
            WORD glyphs[maxText];
            ok = GetGlyphIndicesW(dc, wideText, count, glyphs, GGI_MARK_NONEXISTING_GLYPHS) == DWORD(count);
            for (int i = 0; ok && i < count; ++i)
                if (wideText[i] >= L' ' && glyphs[i] == 0xffff) ok = false;
            if (ok) chosen = Byte(height);
        }
        if (previous) SelectObject(dc, previous);
        DeleteObject(font);
        if (!ok || chosen || !rect.right || !rect.bottom) break;
        height = std::min(height * s.width / rect.right, height * s.height / rect.bottom);
        if (height < 6) break;
    }
    DeleteDC(dc);
    return chosen;
}

// A managed replacement has the same dimensions and straight-alpha format
// as the client's material. No render-target, viewport or scene changes.
Texture *unicodeSign(IDirect3DDevice9 *device, const Sign &s, const char *text, unsigned count,
                     bool &retry) {
    retry = false;
    if (!device || s.width <= 0 || s.width > 512 || s.height <= 0 || s.height > 512) return nullptr;
    auto pixels = std::unique_ptr<uint32_t[]>(new (std::nothrow) uint32_t[s.width * s.height]);
    if (!pixels || !sur::sur_material(text, count, s.width, s.height, s.size, s.align,
                                       s.color, s.background, pixels.get(), s.width * s.height))
        return nullptr;
    retry = true;
    Texture *texture = nullptr;
    if (FAILED(device->CreateTexture(s.width, s.height, 1, 0, D3DFMT_A8R8G8B8,
                                     D3DPOOL_MANAGED, &texture, nullptr))) return nullptr;
    D3DLOCKED_RECT lock{};
    if (FAILED(texture->LockRect(0, &lock, nullptr, 0))) {
        texture->Release();
        return nullptr;
    }
    for (int y=0; y<s.height; ++y)
        std::memcpy(static_cast<Byte*>(lock.pBits)+lock.Pitch*y, pixels.get()+s.width*y, s.width*4);
    if (FAILED(texture->UnlockRect(0))) {
        texture->Release();
        return nullptr;
    }
    return texture;
}

// No COM reference to a game resource is kept. A fresh snapshot is required
// for every selection, including a reused object ID or a restyled slot.
struct Store {
    static constexpr unsigned limit = 8 * 1024 * 1024;
    struct Entry {
        Sign sign;
        Texture *texture;
        unsigned seen, retry;
        bool rejected, original;

        unsigned bytes() const { return 4 * sign.width * sign.height; }
    };
    std::array<Entry, 96> entries{};
    unsigned generation = 0, frame = 1, cursor = 0, bytes = 0;
    bool fontsReady = false;

    void clear(Entry &entry) {
        if (entry.texture) {
            bytes -= entry.bytes();
            entry.texture->Release();
            entry.texture = nullptr;
        }
        entry.seen = entry.retry = 0;
        entry.rejected = entry.original = false;
    }

    void reset() {
        for (auto &entry : entries) clear(entry);
        generation = cursor = 0;
        frame = 1;
    }

    void sync(unsigned epoch) {
        if (epoch != generation) {
            reset();
            generation = epoch;
        }
        // Reobserve a sign on its next real bind after the first download.
        // Retain every working texture and all unrelated ownership checks.
        if (!fontsReady && sur::sur_ready()) {
            fontsReady = true;
            for (auto &entry : entries)
                if (entry.seen && !entry.texture) clear(entry);
        }
    }

    Texture *select(const void *object, Background *background, unsigned epoch, bool *observed = nullptr,
                    IDirect3DDevice9 *device = nullptr, bool *original = nullptr) {
        sync(epoch);
        if (!epoch) return nullptr;
        // Most binds are ordinary textures. Only copy a matching sign's
        // bytes, and never zero the entire source buffer in the hot path.
        Sign key;
        if (!snapshot(object, background, key)) return nullptr;
        if (observed) *observed = true;
        Entry *slot = nullptr;
        for (auto &entry : entries) {
            if (entry.seen && entry.sign.same(key)) {
                entry.seen = frame;
                if (original) *original = entry.original;
                return entry.texture;
            }
            if (!slot || entry.seen < slot->seen) slot = &entry;
        }
        if (slot->seen && frame - slot->seen < 2) return nullptr;
        clear(*slot);
        std::memcpy(&slot->sign, &key, offsetof(Sign, text) + key.length + 1);
        slot->seen = frame;
        if (original) *original = false;
        if (!fontsReady || !device || !(epoch & 1) ||
            std::all_of(key.text, key.text + key.length, [](Byte c) { return c < 128; }))
            return nullptr;

        // The first sample happens before Present. Never bind a previous
        // owner's texture or wait for translation. Only the exact source
        // decoded by a trusted server page can be shown at this point.
        char decoded[4097];
        const auto count = material_source(key.text, key.length, decoded, sizeof(decoded), epoch);
        if (!count || count >= sizeof(decoded) || !reserve(slot->bytes())) return nullptr;
        bool retry = false;
        slot->texture = unicodeSign(device, key, decoded, count, retry);
        if (slot->texture) {
            bytes += slot->bytes();
            slot->original = true;
            if (original) *original = true;
        }
        return slot->texture;
    }

    bool reserve(unsigned count) {
        while (bytes + count > limit) {
            Entry *oldest = nullptr;
            for (auto &entry : entries)
                if (entry.texture && frame - entry.seen >= 2 && (!oldest || entry.seen < oldest->seen))
                    oldest = &entry;
            if (!oldest) return false;
            clear(*oldest);
        }
        return true;
    }

    void pump(unsigned epoch, void *manager, Create create, Translate translate,
              IDirect3DDevice9 *device = nullptr) {
        sync(epoch);
        if (!epoch || !manager || !create || !translate) return;
        for (auto &entry : entries)
            if (entry.seen && frame - entry.seen > 180) clear(entry);

        // At most eight polls and one texture creation per client pass.
        unsigned polls = 0;
        for (unsigned n = 0; n < entries.size() && polls < 8; ++n) {
            auto &entry = entries[cursor];
            cursor = (cursor + 1) % entries.size();
            if (entry.seen != frame || (entry.texture && !entry.original) ||
                entry.rejected || entry.retry > frame) continue;
            auto &s = entry.sign;
            char text[maxText + 1]{};
            ++polls;
            const auto count = translate(s.text, s.length, text, sizeof(text), s.color & 0xffffff);
            if (!count) continue;
            if (count > maxText || std::memchr(text, 0, count) ||
                (count == s.length && !std::memcmp(text, s.text, count) &&
                 (translate != material_translate ||
                  std::all_of(text, text + count, [](Byte c) { return c < 128; })))) {
                entry.rejected = true;
                continue;
            }
            // Charge a replacement to the same slot. A failed allocation,
            // fit check or retry must leave the readable original intact.
            if (!entry.texture && !reserve(entry.bytes())) continue;
            Texture *next = nullptr;
            bool retry = false;
            if (std::any_of(text, text + count, [](Byte c) { return c >= 128; })) {
                if (!fontsReady) continue;
                next = unicodeSign(device, s, text, count, retry);
            } else if (const Byte size = fit(s, text, int(count))) {
                retry = true;
                next = create(manager, text, s.font, size, s.width, s.height,
                              s.color, s.background, s.bold != 0, s.align);
            }
            if (next) {
                if (entry.texture) entry.texture->Release();
                else bytes += entry.bytes();
                entry.texture = next;
                entry.original = false;
            } else {
                if (retry) entry.retry = frame + 120;
                else entry.rejected = true;
                if (translate == material_translate) material_event(3);
            }
            break;
        }
        if (++frame == 0) reset();
    }
};

struct PresentCadence {
    ULONGLONG lastPresent = 0;
    bool presented = false;

    void record(ULONGLONG now) {
        lastPresent = now;
        presented = true;
    }

    bool usePool(ULONGLONG now) const {
        return !presented || now - lastPresent >= 250;
    }
};

struct Layout {
    Byte *pool = nullptr, *bind = nullptr, *lost = nullptr;
    void **manager = nullptr;
    void **object = nullptr;
    unsigned *active = nullptr;
    IDirect3DDevice9 **device = nullptr;
    Create create = nullptr;
};

template<size_t N> bool match(const Byte *p, const char (&bytes)[N]) {
    return std::memcmp(p, bytes, N - 1) == 0;
}

struct Image : compat::Image {
    template<class T> T *global(const Byte *instruction) const {
        auto slot = field<T *>(instruction, 0);
        return contains(slot, sizeof(T), IMAGE_SCN_MEM_WRITE) ? slot : nullptr;
    }
    Byte *relative(const Byte *displacement, unsigned length) const {
        auto target = reinterpret_cast<Byte *>(uintptr_t(displacement) + 4 + field<unsigned>(displacement, 0));
        return contains(target, length, IMAGE_SCN_MEM_EXECUTE) ? target : nullptr;
    }

    // Follow the pool's actual constructor call. Its sibling shutdown loop
    // has the same prologue. DL has a different pool size, which we never use.
    bool construction(Byte *p, Layout &out) const {
        if (!match(p, "\x53\x8b\xd9\x8b\x03\x57\x33\xff\x85\xc0\x7c\x2d\x56\x8d\xb3") ||
            !match(p + 0x13, "\x8b\x86") || field<unsigned>(p, 15) + field<unsigned>(p, 21) != 4 ||
            !match(p + 0x19, "\x85\xc0\x74\x11\x8b\x0e\x8b\x81\x8b\x11\0\0\x85\xc0\x74\x05\xe8") ||
            !match(p + 0x2e, "\x8b\x03\x47\x83\xc6\x04\x3b\xf8\x7e\xdb\x5e\x5f\x5b\xc3")) return false;
        auto c = relative(p + 0x2a, 0xa8);
        if (!c || !match(c, "\x83\xec\x08\x53\x55\x56\x8b\xe9\x57\x8d\xbd\xdb\x02\0\0"
                             "\x8d\xb5\x31\x04\0\0\xbb\x10\0\0\0") ||
            !match(c + 0x20, "\x8b\x87\x3c\xff\xff\xff\x85\xc0\x74\x6a\x83\x3f\x02\x75\x65"
                             "\x8b\x47\x40\x85\xc0\x75\x5e\x0f\xb6\x56\xb4") ||
            !match(c + 0x70, "\x8b\x97\xf0\x0d\0\0\x50\x8d\x4e\xb5\x51\x8b\x0d") ||
            !match(c + 0x81, "\x52\xe8") ||
            !match(c + 0x87, "\x89\x87\x70\x0e\0\0\xc7\x47\x40\x01\0\0\0\x81\xc6\xd7\0\0\0"
                             "\x83\xc7\x04\x4b\x75\x80\x5f\x5e\x5d\x5b\x83\xc4\x08\xc3")) return false;
        auto create = relative(c + 0x83, 0x241);
        auto manager = global<void *>(c + 0x7d);
        if (!manager || !create || !match(create, "\x83\xec\x50\x56\x8b\xf1\x8b\x06\x85\xc0") ||
            !match(create + 0x1e5, "\xff\x52\x38") ||
            !match(create + 0x235, "\xc2\x24\0\x33\xc0\x5e\x83\xc4\x50\xc2\x24\0")) return false;
        out.manager = manager;
        out.create = reinterpret_cast<Create>(create);
        return true;
    }

    bool selection(Byte *p, Layout &out) const {
        if (!match(p + 5, "\x85\xc0\x56\x57\x8b\x7c\x24\x14\x74\x34\x8b\x0d") ||
            !match(p + 0x15, "\x85\xc9\x74\x2a\x33\xc0\xa3") ||
            !match(p + 0x20, "\x39\xbc\x81\x0b\x11\0\0\x75\x0f\x8b\x94\x81\x4b\x11\0\0\x85\xd2\x0f\x85") ||
            !match(p + 0x38, "\x40\x83\xf8\x10\xa3") || !match(p + 0x41, "\x75\xdd")) return false;
        auto chosen = relative(p + 0x34, 33);
        if (!chosen || !match(chosen, "\x8b\x84\x81\x4b\x11\0\0\x8b\x4c\x24\x10\x8b\x15") ||
            !match(chosen + 17, "\x8b\x32\x50\x51\x52\xff\x96\x04\x01\0\0\x5f\x5e\xc2\x0c\0")) return false;
        out.active = global<unsigned>(p + 1);
        out.object = global<void *>(p + 0x11);
        out.device = global<IDirect3DDevice9 *>(chosen + 13);
        return out.active && out.object && out.device;
    }

    unsigned resolve(Layout &out) {
        // Client::open verified the on-disk image. The loaded DOS prefix
        // can differ, so use the live NT headers and verify every callback.
        if (!mappedHeaders() || size > 0x10000000) return 0;
        for (unsigned pass = 0; pass < 2; ++pass) {
            for (unsigned i = 0; i < count; ++i) {
                const auto &s = sections[i];
                if (!(s.Characteristics & IMAGE_SCN_MEM_EXECUTE) ||
                    (s.Characteristics & IMAGE_SCN_MEM_DISCARDABLE)) continue;
                const auto n = std::min(s.SizeOfRawData, s.Misc.VirtualSize);
                auto start = base + s.VirtualAddress;
                for (unsigned j = 0; j < n; ++j) {
                    auto p = start + j;
                    if (!pass) {
                        if (*p == 0x53 && n - j >= 60 && construction(p, out)) {
                            if (out.pool) return 2;
                            out.pool = p;
                        }
                        if (*p == 0xa1 && n - j >= 67 && selection(p, out)) {
                            if (out.bind) return 3;
                            out.bind = p;
                        }
                    } else if (*p == 0x8b && n - j >= 15 && p[1] == 0x0d &&
                               field<void **>(p, 2) == out.manager &&
                               match(p + 6, "\x3b\xce\x74\x05\xe8")) {
                        // Only the loss handler called on this material manager.
                        auto lost = relative(p + 11, 45);
                        if (!lost || !match(lost, "\x56\x8b\xf1\x8b\x46\x08\x85\xc0\x74\x0d\x8b\x08\x50\xff\x51\x08") ||
                            !match(lost + 0x17, "\x8b\x46\x04\x85\xc0\x74\x0d\x8b\x10\x50\xff\x52\x08"
                                                "\xc7\x46\x04\0\0\0\0\x5e\xc3")) continue;
                        if (out.lost) return 4;
                        out.lost = lost;
                    }
                }
            }
            if (!out.pool) return 2;
            if (!out.bind) return 3;
        }
        return out.lost ? 1 : 4;
    }
};

unsigned discover(void *module, unsigned size, Layout &out) {
    __try {
        Image image{{static_cast<Byte *>(module), size}};
        return image.resolve(out);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }
}

Layout layout;
Method originalPool = nullptr, originalLost = nullptr;
Bind originalBind = nullptr;
void *presentTarget = nullptr, *originalPresent = nullptr;
Store store;
PresentCadence cadence;
std::atomic<bool> enabled{false};
std::recursive_mutex guard;
thread_local bool generating = false;

// Called with guard held, outside a game scene. The native factory opens and
// closes its own render-to-texture scene on this device.
void pump() {
    const unsigned epoch = material_epoch();
    if (!epoch) {
        store.sync(0);
        return;
    }
    void *manager = *layout.manager;
    if (!manager || !field<void *>(manager, 0) || !field<void *>(manager, 4)) {
        store.reset();
        return;
    }
    generating = true;
    store.pump(epoch, manager, layout.create, material_translate, *layout.device);
    generating = false;
}

HRESULT WINAPI present(IDirect3DDevice9 *device, const RECT *source, const RECT *dest,
                       HWND window, const RGNDATA *dirty) {
    if (!generating) drawUiBeforePresent(device);
    const auto result = reinterpret_cast<Present>(originalPresent)(device, source, dest, window, dirty);
    if (SUCCEEDED(result) && enabled.load(std::memory_order_acquire) &&
        !generating && device == *layout.device) {
        std::lock_guard<std::recursive_mutex> lock(guard);
        cadence.record(GetTickCount64());
        pump();
    }
    return result;
}

// Both the UI and material scheduler use the same device callback. Neither
// feature depends on discovering the other's native game interfaces.
bool watchPresent(IDirect3DDevice9 *device) {
    std::lock_guard<std::recursive_mutex> lock(guard);
    auto target = (*reinterpret_cast<void ***>(device))[17];
    if (!presentTarget) {
        presentTarget = target;
        room_attach(target, reinterpret_cast<void *>(present), &originalPresent);
    }
    return target == presentTarget && originalPresent;
}

void __fastcall build(void *pool, void *) {
    originalPool(pool);
    if (!enabled.load(std::memory_order_acquire) || generating) return;
    std::lock_guard<std::recursive_mutex> lock(guard);
    // Some clients run the constructor only on streaming changes. Keep this
    // path for devices that do not dispatch through the observed Present.
    if (cadence.usePool(GetTickCount64())) pump();
}

HRESULT WINAPI bind(void *proxy, DWORD stage, Background *background) {
    if (enabled.load(std::memory_order_acquire) && background && !generating && *layout.active &&
        *layout.object && *layout.device) {
        const auto epoch = material_epoch();
        if (!epoch) return originalBind(proxy, stage, background);
        std::lock_guard<std::recursive_mutex> lock(guard);
        bool observed = false, original = false;
        auto replacement = store.select(*layout.object, background, epoch, &observed, *layout.device, &original);
        if (observed && !presentTarget) watchPresent(*layout.device);
        // Dispatch only the verified text branch; do not write through an
        // object pointer or change any other binding on this device.
        if (replacement && epoch == material_epoch()) {
            auto result = (*layout.device)->SetTexture(stage, replacement);
            if (SUCCEEDED(result)) {
                material_event(original ? 4 : 1);
                return result;
            }
        }
    }
    return originalBind(proxy, stage, background);
}

void __fastcall lost(void *manager, void *) {
    {
        std::lock_guard<std::recursive_mutex> lock(guard);
        store.reset();
        cadence = {};
    }
    if (enabled.load(std::memory_order_acquire)) material_event(2);
    originalLost(manager);
}
} // namespace material_text

bool watchUiPresent(IDirect3DDevice9 *device) {
    return material_text::watchPresent(device);
}

extern "C" unsigned material_text_discover(void *module, unsigned size, void **sites) {
    material_text::Layout found;
    auto status = material_text::discover(module, size, found);
    if (status == 1 && sites) {
        sites[0] = found.pool;
        sites[1] = found.bind;
        sites[2] = found.lost;
    }
    return status;
}

extern "C" unsigned material_text_start(void *module, unsigned size) {
    namespace m = material_text;
    auto status = m::discover(module, size, m::layout);
    if (status != 1) return status;
    // Keep callbacks transparent until all continuations are installed.
    if (!room_attach(m::layout.lost, reinterpret_cast<void *>(m::lost), reinterpret_cast<void **>(&m::originalLost)) ||
        !room_attach(m::layout.pool, reinterpret_cast<void *>(m::build), reinterpret_cast<void **>(&m::originalPool)) ||
        !room_attach(m::layout.bind, reinterpret_cast<void *>(m::bind), reinterpret_cast<void **>(&m::originalBind)))
        return 5;
    m::enabled.store(true, std::memory_order_release);
    return 1;
}

#include "../fixture/material.inl"
