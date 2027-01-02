// Called only by Translator's verified owners. No D3D frame or font hook.
#include <algorithm>
#include <cmath>
#include <memory>
#include <new>
#include <string_view>
#include "engine.h"
extern "C" bool st_gta_backend_available();
extern "C" void st_unicode_drawn(unsigned);
extern "C" void st_screen_probe(unsigned, unsigned, int);
#include "bindings.inl"
namespace {
int bundledWide(void *font, void *sprite, const wchar_t *s, int n, RECT *rect, DWORD flags, DWORD colour,
                bool uniformInk = false) {
    int drawn = sur::sur_wide(font, sprite, s, n, rect, flags, colour, uniformInk);
    if (drawn && !(flags & DT_CALCRECT) && base)
        st_unicode_drawn(3);
    return drawn;
}
int WINAPI unicodeWide(void *font, void *sprite, const wchar_t *s, int n, RECT *rect, DWORD flags,
                       DWORD colour) {
    int result = bundledWide(font, sprite, s, n, rect, flags, colour);
    return result ? result : nativeWide(font)(font, sprite, s, n, rect, flags, colour);
}

bool measureWide(void *font, const wchar_t *s, int n, RECT &rect, DWORD colour) {
    return sur::sur_measure_wide(font, s, n, &rect, colour);
}
DrawTextWide wide(void *font) { return font && nativeWide(font) ? unicodeWide : nullptr; }
unsigned unpackColour(unsigned c) { return (c & 0xff00ff00) | ((c & 255) << 16) | ((c >> 16) & 255); }
} // namespace

// mode 0 measures, 1 draws inside ProcessCurrentString and 2/3 are direct/bottom PrintString.
using FontPrint = void(__cdecl *)(float, float, char *);
struct FontCall {
    const unsigned char *details;
    const unsigned *palette;
    IDirect3DDevice9 *device;
    float width, height;
    void(__cdecl *flush)();
    const KeyRun *keys = nullptr;
    const FontSheet *sheet = nullptr;
};
// Only a byte-identical continuation with no inherited paint can be sent
// straight to the original CFont. The already resolved scratch is the
// authority. No field contents or role-specific vocabulary are inferred.
static std::string_view nativeContinuation(std::string_view current, std::string_view value) {
    auto suffix = [](std::string_view s) {
        const auto first = s.find('~');
        if (first == s.npos || first == 0 || first + 3 >= s.size())
            return std::string_view{};
        s.remove_prefix(first);
        return (s.substr(0, 3) == "~n~" || s.substr(0, 3) == "~N~") ? s : std::string_view{};
    };
    const auto row = suffix(current);
    if (row.empty() || row.size() > 255 || row != suffix(value) || row[3] == '*' ||
        row.find(' ', 3) != row.npos ||
        row.find("~n~", 3) != row.npos || row.find("~N~", 3) != row.npos ||
        !std::all_of(row.begin(), row.end(), [](unsigned char ch) { return ch >= 32 && ch < 127; }))
        return {};
    return row.substr(3);
}

// The byte values in CFontDetails are sign-extended by the game. A
// negative edge tightens the pen advance and only reverses the order of
// the eight outline passes. A drop shadow has one directional offset.
static float fontDistance(unsigned char value) {
    return float(value < 128 ? int(value) : int(value) - 256);
}

static int paintGta(const FontCall &font, const char *text, unsigned len, float x, float y, unsigned mode,
                    unsigned source, float budget, FontPrint print = nullptr,
                    std::string_view current = {}) {
    if (!text || !len || len > 4096 || mode > 3 || source > 2 || !font.details || !font.device ||
        !(font.width >= 1 && font.width <= 65536 && font.height >= 1 && font.height <= 65536))
        return 0;
    const auto d = font.details;
    if (d[52] > 1 || d[53] > 2 || field<float>(d, 12) != 0 || (d[24] && !d[25]))
        return 0;
    if (mode >= 2 && d[27] && !print)
        return 0;
    const unsigned role = d[53] ? (d[53] == 1 ? 3 : 2) : d[52];
    unsigned align = d[25] ? 1 : d[26] ? 2 : 0;
    float wrap = align == 1   ? field<float>(d, 44)
                 : align == 2 ? x - field<float>(d, 48)
                              : field<float>(d, 40) - x;
    float sx = field<float>(d, 4), sy = field<float>(d, 8);
    if (!std::isfinite(wrap) || sx <= 0 || sy <= 0)
        return 0;
    const float amount = d[54] ? fontDistance(d[54]) : std::abs(fontDistance(d[59]));
    sur::Paint paint{0,
                     role,
                     align,
                     unsigned(!d[29]),
                     unpackColour(field<unsigned>(d, 0)),
                     unpackColour(field<unsigned>(d, 55)),
                     unsigned(!d[54] && d[59]),
                     1,
                     sx,
                     sy,
                     std::clamp(wrap, 0.f, 65536.f),
                     fontDistance(d[60]),
                     amount * font.width / 640.f,
                     amount * font.height / 448.f};
    // The host owns explicit TextDraw rows. A translated label should not
    // push its following rows down when a small horizontal adjustment fits.
    const std::string_view value(text, len);
    const bool rows = value.find("~n~") != value.npos || value.find("~N~") != value.npos;
    const float inset = 2 * std::abs(paint.dx) + 4.f;
    if (source == 0 && rows && paint.wrap > inset) {
        paint.multiline = align == 1 && !d[27] ? 3 : 2;
        // The layout width is pen advance. Leave space for the actual ink
        // on both sides before constraining the changed row.
        paint.wrap -= inset;
    }
    const bool bound = font.keys && font.keys->used;
    const auto native = !bound && source == 0 && mode == 2 && print && !d[27] && align == 1 && rows
                            ? nativeContinuation(current, value) : std::string_view{};
    // Take a copy before calling out to a renderer, which may flush client state.
    char continuation[256];
    if (!native.empty()) {
        std::memcpy(continuation, native.data(), native.size());
        continuation[native.size()] = 0;
    }
    // A standalone controller row may use the player's own button art.
    // Preserve its original ownership contract even when the portable
    // renderer can draw a substitute. Directional sprites have PC artwork
    // and may occur anywhere in translated text.
    const auto controllerRow = [](std::string_view field) {
        while (!field.empty()) {
            const auto open = field.find('~');
            if (open == field.npos || field.size() - open < 3)
                break;
            field.remove_prefix(open);
            if (field[2] != '~')
                break;
            const char tag = field[1];
            field.remove_prefix(3);
            if ((tag == 'n' || tag == 'N') && field.size() >= 3 && field[0] == '~' &&
                field[2] == '~' && std::string_view("xXoOqQtTaAmMjJvVcC").find(field[1]) != field.npos)
                return true;
        }
        return false;
    };
    bool delegate = !bound && source == 0 && mode == 2 && print && !d[27] && align == 1 && rows &&
                    controllerRow(value);
    if (delegate) {
        if (native.empty())
            return 0;
        len -= unsigned(native.size()) + 3;
    }
    if (std::memchr(text, '~', len)) {
        if (!font.palette)
            return 0;
        const auto colours = font.palette;
        paint.hasPalette = 1;
        for (int i = 0; i < 12; ++i)
            paint.palette[i] = unpackColour(colours[i]);
    }
    sur::Draw draw{font.device, nullptr, x, y, nullptr, font.flush, true};
    sur::Result result{};
    sur::Bindings bindings{};
    std::unique_ptr<sur::Cell[]> cells;
    if (bound) {
        FontSheet live{};
        const auto sheet = font.sheet ? font.sheet : &live;
        if (!font.sheet && !activeSheet(d[52], font.device, live, role, rows)) {
            st_screen_probe(role, rows, 16);
            return 0;
        }
        cells.reset(new(std::nothrow) sur::Cell[len]{});
        if (!cells) return 0;
        for (unsigned i = 0; i < len; ++i) {
            unsigned char code = font.keys->bytes[i];
            if (!code) continue;
            unsigned slot = fontSlot(code, role);
            if (slot > 208) { st_screen_probe(role, rows, 17); return 0; }
            cells[i] = {uint8_t(slot+1), sheet->widths[paint.fixed ? 209 : slot]};
        }
        bindings = {sheet->texture, cells.get()};
    }
    auto submit = [&]() {
        auto status = sur::sur_draw_cells(text, len, &paint, &draw, &result, cells ? &bindings : nullptr);
        // Prefer a single surface for all ordinary rows. Only an unsupported
        // control in a byte-identical continuation needs the native font.
        if (status == sur::DrawStatus::Unsupported && draw.measure && !delegate && !native.empty()) {
            delegate = true;
            len -= unsigned(native.size()) + 3;
            status = sur::sur_draw_cells(text, len, &paint, &draw, &result, cells ? &bindings : nullptr);
        }
        if (status != sur::DrawStatus::Ok && !source)
            st_screen_probe(role, rows, int(status));
        return status == sur::DrawStatus::Ok;
    };
    if (source == 2) {
        if (!std::isfinite(budget) || budget <= 0.f)
            return 0;
        paint.wrap = 0.f;
    }
    if (!submit())
        return 0;
    if (source == 2) {
        const float unit = font.width / 640.f;
        const float limit = budget * unit;
        if (!(unit > 0) || result.lines != 1)
            return 0;
        // Match the menu's horizontal scale steps. The row height and anchors stay live.
        for (int i = 0; result.advance > limit && i < 11; ++i) {
            paint.sx -= .05f * unit;
            if (paint.sx <= 0.f || !submit())
                return 0;
        }
        if (result.advance > limit)
            return 0;
    }
    if (mode == 0)
        return int(result.lines);
    if (mode == 3)
        draw.y -= result.height;
    const float screenW = font.width, screenH = font.height;
    // Keep moving labels on the same cached texture while their ink is
    // inside the viewport. Only boundary crossings need CFont pen culling.
    if (draw.x + result.left < 0.f || draw.y + result.top < 0.f ||
        draw.x + result.left + result.w > screenW || draw.y + result.top + result.h > screenH) {
        paint.bounds[0] = -draw.x;
        paint.bounds[1] = -draw.y;
        paint.bounds[2] = screenW - draw.x;
        paint.bounds[3] = screenH - draw.y;
        if (!submit())
            return 0;
    }
    if (mode >= 2 && d[27]) {
        // Only the client font call may consume Background. GTA's spacing
        // cell has no quads in all four styles. Bare breaks can emit a stale
        // subfont glyph. Never write these controls into the original field.
        if (!result.lines || result.lines > 128)
            return 0;
        char spacing[128 * 4]{'_'};
        for (unsigned i = 1; i < result.lines; ++i)
            std::memcpy(spacing + i * 4 - 3, "~n~_", 4);
        print(x, draw.y, spacing);
    }
    draw.measure = false;
    if (!submit())
        return 0;
    if (bound) st_screen_probe(role, rows, 18);
    if (delegate) {
        print(x, draw.y + result.height, continuation);
        st_screen_probe(role, 1, 15);
        return int(result.lines) + 1;
    }
    return int(result.lines);
}

static int renderGta(const char *text, unsigned len, float x, float y, unsigned mode, unsigned source,
                     float budget, FontPrint print = nullptr, unsigned role = 0, unsigned rows = 0,
                     std::string_view current = {}, const KeyRun *keys = nullptr) {
    const bool ready = sur::sur_ready();
    if (!ready || !st_gta_backend_available()) {
        if (!source)
            st_screen_probe(role, rows, ready ? 6 : 5);
        return 0;
    }
    const FontCall font{
        reinterpret_cast<const unsigned char *>(0xc71a60), reinterpret_cast<const unsigned *>(0xbab22c),
        *reinterpret_cast<IDirect3DDevice9 **>(0xc97c28),  float(*reinterpret_cast<int *>(0xc17044)),
        float(*reinterpret_cast<int *>(0xc17048)),         reinterpret_cast<void(__cdecl *)()>(0x719840), keys};
    const int lines = paintGta(font, text, len, x, y, mode, source, budget, print, current);
    if (lines && mode != 0)
        st_unicode_drawn(source);
    if (!lines && !source)
        st_screen_probe(role, rows, 4);
    return lines;
}

extern "C" int st_menu_unicode(const char *text, unsigned len, float x, float y, unsigned mode,
                               float budget) {
    return renderGta(text, len, x, y, mode, 2, budget);
}
