// Called only by Translator's verified owners. No D3D frame or font hook.
#include <algorithm>
#include <cmath>
#include <memory>
#include <new>
#include "engine.h"
extern "C" bool st_gta_backend_available();
extern "C" void st_unicode_drawn(unsigned);
namespace {
int bundledWide(void *font, void *sprite, const wchar_t *s, int n, RECT *rect, DWORD flags, DWORD colour,
                bool uniformInk = false) {
    if (!font || !s || !rect || n <= 0 || n > 4096 ||
        (flags & ~(DT_CALCRECT | DT_SINGLELINE | DT_CENTER | DT_RIGHT | DT_BOTTOM | DT_VCENTER | DT_NOCLIP |
                   DT_NOPREFIX | DT_EXPANDTABS)) ||
        std::any_of(s, s + n, [](wchar_t c) { return c == L'\n' || c == L'\t' || c == L'\r'; }) ||
        std::all_of(s, s + n, [](wchar_t c) { return c < 128; }))
        return 0;
    auto table = *static_cast<void ***>(font);
    using GetDC = HDC(WINAPI *)(void *);
    using GetDevice = HRESULT(WINAPI *)(void *, IDirect3DDevice9 **);
    if (!table[8] || !table[3])
        return 0;
    auto dc = reinterpret_cast<GetDC>(table[8])(font);
    if (!dc)
        return 0;
    WORD indices[4096];
    const DWORD mapped = GetGlyphIndicesW(dc, s, n, indices, GGI_MARK_NONEXISTING_GLYPHS);
    const bool native = mapped == DWORD(n) && std::none_of(indices, indices + n, [](WORD glyph) {
                            return !glyph || glyph == 0xffff;
                        });
    TEXTMETRICW metrics{};
    if (!GetTextMetricsW(dc, &metrics) || metrics.tmHeight < 3 || metrics.tmHeight > 512)
        return 0;
    char utf8[4096];
    int len = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, s, n, utf8, sizeof utf8, nullptr, nullptr);
    if (!len || (native && !sur::sur_complex(utf8, unsigned(len))))
        return 0;
    IDirect3DDevice9 *dev = nullptr;
    if (FAILED(reinterpret_cast<GetDevice>(table[3])(font, &dev)) || !dev)
        return 0;
    float scale = metrics.tmHeight / 20.f;
    float width = float(rect->right) - rect->left, height = float(rect->bottom) - rect->top;
    unsigned align = flags & DT_CENTER ? 1 : flags & DT_RIGHT ? 2 : 0;
    sur::Paint paint{1, 1, align, 0, colour, 0, 0, 0, scale, scale, 0, 0, 0, 0};
    paint.uniformInk = uniformInk;
    float top = float(rect->top);
    if (flags & DT_VCENTER)
        top += (height - metrics.tmHeight) / 2;
    else if (flags & DT_BOTTOM)
        top += height - metrics.tmHeight;
    sur::Draw draw{dev,
                   sprite,
                   rect->left + width * align * .5f,
                   top,
                   (flags & DT_NOCLIP) ? nullptr : rect,
                   nullptr,
                   bool(flags & DT_CALCRECT)};
    sur::Result img{};
    bool done = sur::sur_draw(utf8, unsigned(len), &paint, &draw, &img);
    dev->Release();
    if (!done)
        return 0;
    if (draw.measure) {
        rect->right = rect->left + LONG(ceilf(img.advance));
        rect->bottom = rect->top + metrics.tmHeight;
    } else if (base)
        st_unicode_drawn(3);
    return metrics.tmHeight;
}
int WINAPI unicodeWide(void *font, void *sprite, const wchar_t *s, int n, RECT *rect, DWORD flags,
                       DWORD colour) {
    int result = bundledWide(font, sprite, s, n, rect, flags, colour);
    return result ? result : nativeWide(font)(font, sprite, s, n, rect, flags, colour);
}

// Keep the stock sentinel adjustment for native fonts. The shaped run includes
// trailing spaces already. Subtracting a native M from a shaped M changes tab stops.
bool measureWide(void *font, const wchar_t *s, int n, RECT &rect, DWORD colour) {
    constexpr DWORD flags = DT_CALCRECT | DT_SINGLELINE;
    if (bundledWide(font, nullptr, s, n, &rect, flags, colour))
        return true;
    auto text = nativeWide(font);
    if (!text || n <= 0)
        return false;
    if (s[n - 1] != L' ')
        return text(font, nullptr, s, n, &rect, flags, colour) != 0;
    auto probe = std::wstring(s, n) + L"M";
    RECT extra{};
    if (!text(font, nullptr, probe.c_str(), n + 1, &rect, flags, colour) ||
        !text(font, nullptr, L"M", 1, &extra, flags, colour))
        return false;
    rect.right -= extra.right;
    return true;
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
};
static int paintGta(const FontCall &font, const char *text, unsigned len, float x, float y, unsigned mode,
                    unsigned source, float budget, FontPrint print = nullptr) {
    if (!text || !len || len > 4096 || mode > 3 || source > 2 || !font.details || !font.device ||
        !(font.width >= 1 && font.width <= 65536 && font.height >= 1 && font.height <= 65536))
        return 0;
    const auto d = font.details;
    if (d[52] > 1 || d[53] > 2 || field<float>(d, 12) != 0 || d[24])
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
    float amount = d[54] ? float(d[54]) : float(d[59]);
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
                     (std::max)(wrap, 0.f),
                     float(d[60]),
                     amount * font.width / 640.f,
                     amount * font.height / 480.f};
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
    if (source == 2) {
        if (!std::isfinite(budget) || budget <= 0.f)
            return 0;
        paint.wrap = 0.f;
    }
    if (!sur::sur_draw(text, len, &paint, &draw, &result))
        return 0;
    if (source == 2) {
        const float unit = font.width / 640.f;
        const float limit = budget * unit;
        if (!(unit > 0) || result.lines != 1)
            return 0;
        // Match the menu's horizontal scale steps. The row height and anchors stay live.
        for (int i = 0; result.advance > limit && i < 11; ++i) {
            paint.sx -= .05f * unit;
            if (paint.sx <= 0.f || !sur::sur_draw(text, len, &paint, &draw, &result))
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
        if (!sur::sur_draw(text, len, &paint, &draw, &result))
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
    if (!sur::sur_draw(text, len, &paint, &draw, &result))
        return 0;
    return int(result.lines);
}

static int renderGta(const char *text, unsigned len, float x, float y, unsigned mode, unsigned source,
                     float budget, FontPrint print = nullptr) {
    if (!st_gta_backend_available())
        return 0;
    const FontCall font{
        reinterpret_cast<const unsigned char *>(0xc71a60), reinterpret_cast<const unsigned *>(0xbab22c),
        *reinterpret_cast<IDirect3DDevice9 **>(0xc97c28),  float(*reinterpret_cast<int *>(0xc17044)),
        float(*reinterpret_cast<int *>(0xc17048)),         reinterpret_cast<void(__cdecl *)()>(0x719840)};
    const int lines = paintGta(font, text, len, x, y, mode, source, budget, print);
    if (lines && mode != 0)
        st_unicode_drawn(source);
    return lines;
}

extern "C" int st_menu_unicode(const char *text, unsigned len, float x, float y, unsigned mode,
                               float budget) {
    return renderGta(text, len, x, y, mode, 2, budget);
}
