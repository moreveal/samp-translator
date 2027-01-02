#include <cmath>
// TextDrawPool owns the field IDs. Intercept the shared font call
// only while that owner is drawing. Do not retain client pointers.
namespace {
using Advance = float(__cdecl *)(unsigned char);
using Expand = void(__cdecl *)(char *);
using PrintString = void(__cdecl *)(float, float, char *);
struct PoolScope {
    void *owner;
    unsigned next;
    unsigned frame;
};
thread_local PoolScope *drawingPool = nullptr;
thread_local unsigned poolFrame = 0;
constexpr unsigned fieldCount = 2048 + 256;
}
extern "C" {
Expand gta_expand = nullptr;
Draw gta_pool_original = nullptr;
PrintString gta_print_original = nullptr;
// Returns 0 to pass through, 1 for stock ASCII or 2 for shaped UTF-8.
unsigned st_gta_text(unsigned, unsigned, unsigned, const char *, unsigned, char *);
unsigned st_gta_key_utf8(const char *, unsigned, char *, unsigned);
}

static void __fastcall drawPool(void *self, void *) {
    PoolScope scope{self, 0, ++poolFrame};
    auto previous = drawingPool;
    drawingPool = &scope;
    gta_pool_original(self);
    drawingPool = previous;
}

namespace {
// Each active slot is visited once in ascending order. Match the scratch
// buffer itself, never a substring or the text of an unrelated font call.
int findField(PoolScope &scope, const char *text, unsigned &style, unsigned &length) {
    if (!scope.owner || !text)
        return -1;
    auto pool = static_cast<unsigned char *>(scope.owner);
    for (unsigned i = scope.next; i < fieldCount; ++i) {
        if (field<int>(pool, 4*i) != 1)
            continue;
        auto object = field<const char *>(pool, 4*(fieldCount+i));
        if (!object || object + 801 != text)
            continue;
        scope.next = i + 1;
        style = field<unsigned>(object, 0x987);
        if (style > 3 || field<int>(object, 0x9a3) != -1 ||
            (gta_expand && field<unsigned char>(object, 0x9c0) > 1))
            return -1;
        length = unsigned(strnlen_s(object, 801));
        if (!length || length > 800 || strnlen_s(text, 1602) >= 1602)
            return -1;
        return int(i);
    }
    return -1;
}

// Give the native resolver one protected control at a time. Never feed an
// entire server string to its fixed-size temporary buffer.
template <size_t Size>
bool resolve(const char *src, char (&out)[Size], Expand expand, bool unicode = false) {
    size_t used = 0;
    while (*src) {
        const char *part = src;
        size_t n = 1;
        char key[801];
        if (*src == '~') {
            auto end = strchr(src + 1, '~');
            if (!end)
                return false;
            n = size_t(end + 1 - src);
            if (n == 3 && (src[1] == 'k' || src[1] == 'K')) {
                if (!expand || src[3] != '~')
                    return false;
                end = strchr(src + 4, '~');
                if (!end || end == src + 4 || end - src > 64)
                    return false;
                n = size_t(end + 1 - src);
                memcpy(key, src, n);
                key[n] = 0;
                expand(key);
                part = key;
            }
        }
        src += n;
        if (part == key) {
            n = strnlen_s(key, sizeof key);
            if (!n || n == sizeof key)
                return false;
            // Keep the native expansion byte-exact for ownership checks.
            // Convert only a live binding that is joining a Unicode run.
            if (unicode) {
                const auto room = unsigned(Size - used - 1);
                const auto written = st_gta_key_utf8(key, unsigned(n), out + used, room);
                if (!written || written > room)
                    return false;
                used += written;
                continue;
            }
        }
        if (used + n >= sizeof out)
            return false;
        memcpy(out + used, part, n);
        used += n;
    }
    out[used] = 0;
    return true;
}

// Validate line structure for both surfaces. Only HUD messages use advances.
bool scanLine(const char *&s, Advance advance, float &width, bool &more) {
    width = 0;
    more = false;
    while (*s) {
        unsigned char c = static_cast<unsigned char>(*s++);
        if (c == '~') {
            auto end = strchr(s, '~');
            if (!end)
                return false;
            more = end == s + 1 && (*s == 'n' || *s == 'N');
            s = end + 1;
            if (more)
                break;
            continue;
        }
        if (c < 32)
            return false;
        if (!advance)
            continue;
        float step = advance(static_cast<unsigned char>(c - 32));
        if (!std::isfinite(step) || step < 0)
            return false;
        width += step;
    }
    return std::isfinite(width);
}

template <size_t Size>
bool prepareDraw(const char *raw, const char *current, const char *translated,
                 Expand expand, char (&out)[Size], Advance advance = nullptr,
                 float centeredWidth = 0.f, bool unicode = false) {
    if (strcmp(raw, current) != 0 &&
        (!expand || !resolve(raw, out, expand) || strcmp(out, current) != 0))
        return false;
    if (!resolve(translated, out, expand, unicode))
        return false;
    const char *candidate = out;
    bool a, b;
    do {
        float before, after;
        if (!scanLine(current, advance, before, a) ||
            !scanLine(candidate, advance, after, b) || a != b ||
            (advance && after > before && after > centeredWidth))
            return false;
    } while (a);
    return true;
}
}

static void __cdecl printGta(float x, float y, char *text) {
    auto owner = drawingPool;
    if (owner && text) {
        unsigned style = 0, length = 0;
        int id = findField(*owner, text, style, length);
        if (id >= 0) {
            auto raw = text - 801;
            char translated[4097]{}, replacement[4097];
            unsigned kind = st_gta_text(unsigned(id), owner->frame, style, raw, length, translated);
            auto expand = gta_expand && raw[0x9c0] ? gta_expand : nullptr;
            const std::string_view input(raw, length);
            const unsigned rows = input.find("~n~") != input.npos || input.find("~N~") != input.npos;
            if (kind && !prepareDraw(raw, text, translated, expand, replacement, nullptr, 0.f, kind == 2)) {
                st_screen_probe(style, rows, 3);
            } else if (kind) {
                if (kind == 1) {
                    st_screen_probe(style, rows, 2);
                    gta_print_original(x, y, replacement);
                    return;
                }
                if (kind == 2 && renderGta(replacement, unsigned(strlen(replacement)), x, y,
                                           2, 0, 0.f, gta_print_original, style, rows, text)) {
                    st_screen_probe(style, rows, 1);
                    return;
                }
                st_unicode_drawn(4);
            }
        }
    }
    gta_print_original(x, y, text);
}
extern "C" void *st_gta_pool() { return reinterpret_cast<void *>(&drawPool); }
extern "C" void *st_gta_print() { return reinterpret_cast<void *>(&printGta); }

// The game may have already expanded the key bindings by the time the
// HUD slot reaches CFont. Require the exact owned snapshot after expansion.
extern "C" int st_hud_unicode(const char *raw, const char *current, const char *translated,
                              Expand expand, float x, float y, unsigned mode) {
    char candidate[4097];
    if (!prepareDraw(raw, current, translated, expand, candidate, nullptr, 0.f, true))
        return 0;
    return renderGta(candidate, unsigned(strlen(candidate)), x, y, mode, 1, 0.f);
}

// The HUD also asks the font for line counts before bottom-aligned draws.
// Both calls must use the same fitting rules and retain the original HUD bytes.
extern "C" bool st_hud_fit(const char *raw, const char *current, const char *translated,
                          Advance advance, Expand expand, float centeredWidth, char *out) {
    char candidate[1602];
    if (!advance || !std::isfinite(centeredWidth) ||
        !prepareDraw(raw, current, translated, expand, candidate, advance, centeredWidth))
        return false;
    auto n = strnlen_s(candidate, 128);
    if (!n || n >= 128)
        return false;
    memcpy(out, candidate, n + 1);
    return true;
}

extern "C" bool st_check_gta_owner() {
    char out[1602];
    Advance metrics = [](unsigned char ch) -> float { return ch + 32 == 'W' ? 4.f : 1.f; };
    const char *narrow = "~r~i~n~i~w~";
    const char *wide = "~r~A much longer label~n~WWWWWW~w~";
    if (!st_hud_fit(narrow, narrow, wide, metrics, nullptr, 24.f, out) ||
        strcmp(out, wide) ||
        st_hud_fit(narrow, narrow, wide, metrics, nullptr, 23.f, out) ||
        st_hud_fit(narrow, narrow, "~r~i i~w~", metrics, nullptr, 24.f, out) ||
        st_hud_fit(narrow, "~r~Other~n~i~w~", wide, metrics, nullptr, 24.f, out))
        return false;
    if (!prepareDraw(narrow, narrow, wide, nullptr, out) || strcmp(out, wide) ||
        !prepareDraw("i", "i", "WWWWWW", nullptr, out) || strcmp(out, "WWWWWW") ||
        prepareDraw("ABC", "ABC", "W~n~W", nullptr, out) ||
        prepareDraw("ABC", "ABC", "bad~", nullptr, out) ||
        prepareDraw("ABC", "ABC", "bad\t", nullptr, out))
        return false;
    const char *rawDiscount = "~g~Ck\x9C\x9Aka~w~";
    const char *discount = "~g~Discount~w~";
    if (!st_hud_fit(rawDiscount, rawDiscount, discount, metrics, nullptr, 8.f, out) ||
        strcmp(out, discount) ||
        st_hud_fit(rawDiscount, rawDiscount, discount, metrics, nullptr, 7.f, out) ||
        st_hud_fit(rawDiscount, "~r~TAXI~w~", discount, metrics, nullptr, 80.f, out) ||
        st_hud_fit(rawDiscount, rawDiscount, discount, nullptr, nullptr, 80.f, out) ||
        !prepareDraw(rawDiscount, rawDiscount, discount, nullptr, out) || strcmp(out, discount))
        return false;
    Expand first = [](char *key) { if (!strcmp(key, "~k~~PED_SPRINT~")) memcpy(key, "LSHIFT", 7); };
    Expand second = [](char *key) { if (!strcmp(key, "~k~~PED_SPRINT~")) memcpy(key, "X", 2); };
    auto bound = [&](const char *current, Expand expand) {
        return prepareDraw("~r~W ~k~~PED_SPRINT~", current, "~r~iii ~k~~PED_SPRINT~",
                           expand, out);
    };
    if (!bound("~r~W LSHIFT", first) || strcmp(out, "~r~iii LSHIFT") ||
        !bound("~r~W X", second) || strcmp(out, "~r~iii X") ||
        bound("~r~W X", first) || bound("~r~W X", nullptr) ||
        prepareDraw("W", "Z", "i", nullptr, out) ||
        !prepareDraw("ABC~n~D", "ABC~n~D", "A~n~DE", nullptr, out))
        return false;
    std::array<unsigned, fieldCount * 2> pool{};
    std::array<char, 0x9d6> item{};
    auto put = [&](unsigned at, unsigned v) { memcpy(item.data()+at, &v, 4); };
    put(0x9a3, ~0u);
    put(0x987, 1);
    item[0x9c0] = 1;
    memcpy(item.data(), "ABC", 4);
    char *text = item.data()+801;
    memcpy(text, item.data(), 4);
    for (unsigned id : {0u, 2047u, 2048u, 2303u}) {
        pool[id] = 1;
        pool[id+fieldCount] = reinterpret_cast<unsigned>(item.data());
        PoolScope scope{pool.data(), 0, 1};
        unsigned style = 0, length = 0;
        if (findField(scope, item.data(), style, length) >= 0 ||
            findField(scope, text, style, length) != int(id) || style != 1 || length != 3 ||
            findField(scope, text, style, length) >= 0)
            return false;
        for (auto unsupported : {4u, 5u}) {
            put(0x987, unsupported);
            scope.next = 0;
            if (findField(scope, text, style, length) >= 0)
                return false;
        }
        put(0x987, 1);
        put(0x9a3, 0);
        scope.next = 0;
        if (findField(scope, text, style, length) >= 0)
            return false;
        put(0x9a3, ~0u);
        pool[id] = 0;
    }
    return true;
}
