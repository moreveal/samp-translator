// Feed complete owned measurements into the same GTA path as the host. A
// reference strip above the caption rows exposes all four live font roles.
namespace {
void __cdecl gridContinuation(float x, float y, char *bytes) {
    probeFont.valid &= x == 512.f && std::abs(y - (40.f + 18.f * 1.19f)) < .001f &&
                       !strcmp(bytes, "~x~$60") && probeFont.flushes == 1;
    bytes[0] = 0;
    ++probeFont.boxes;
}

bool previewGridText(IDirect3DDevice9 *device, const char *const *original, const char *const *cells) {
    std::array<unsigned char, 64> details{};
    unsigned palette[12]{};
    palette[4] = 0xffe1e1e1;
    palette[1] = 0xff2c6836;
    const FontCall font{details.data(), palette, device, 2560, 1440, fontFlush};
    auto set = [&](size_t offset, auto v) { memcpy(details.data() + offset, &v, sizeof(v)); };
    set(0, 0xffe1e1e1u);
    set(55, 0xff000000u);
    details[29] = details[25] = details[59] = details[60] = 1;
    details[52] = 1;
    set(4, .58f);
    set(8, 1.19f);
    set(44, 240.f);
    char originalIcon[] = "Agua~n~~x~$60";
    const auto translatedIcon = u8"Вода~n~~x~$60";
    const auto translated = u8"Вода~n~$60";
    const auto saved = details;
    auto check = [&](const char *current, const char *text, int lines, unsigned calls) {
        probeFont = {};
        return paintGta(font, text, unsigned(strlen(text)), 512.f, 40.f, 2, 0, 0.f,
                        gridContinuation, current) == lines && probeFont.valid &&
               probeFont.boxes == calls && probeFont.flushes == unsigned(lines != 0) &&
               details == saved;
    };
    if (!check(originalIcon, translatedIcon, 2, 1) || strcmp(originalIcon, "Agua~n~~x~$60") ||
        !check("Agua~n~$60", translated, 2, 0) ||
        !check("Agua~n~~x~$70", translatedIcon, 0, 0) ||
        !check("~r~Agua~n~~x~$60", u8"~r~Вода~n~~x~$60", 0, 0) ||
        !check("Agua~n~~x~$60~n~B", u8"Вода~n~~x~$60~n~B", 0, 0) ||
        !check("Agua~n~~x~ 60", u8"Вода~n~~x~ 60", 0, 0) ||
        FAILED(device->Clear(0, nullptr, D3DCLEAR_TARGET, 0xff161519, 1, 0)))
        return false;
    auto caption = [&](float x, float y, unsigned role, float sx, float sy, float wrap,
                      const char *raw, const char *translated, int lines) {
        char prepared[4097];
        if (!prepareDraw(raw, raw, translated, nullptr, prepared) || strcmp(prepared, translated))
            return false;
        details[52] = role % 2;
        details[53] = role == 2 ? 2 : role == 3 ? 1 : 0;
        set(4, sx);
        set(8, sy);
        set(44, wrap);
        const auto before = details;
        const unsigned n = unsigned(strlen(prepared));
        probeFont = {};
        const int measured = paintGta(font, prepared, n, x, y, 0, 0, 0.f);
        if (!measured || probeFont.flushes || (lines && measured != lines))
            return false;
        return paintGta(font, prepared, n, x, y, 2, 0, 0.f, fontSpacing) == measured &&
               details == before && probeFont.flushes == 1;
    };
    for (unsigned role = 0; role < 4; ++role) {
        const float y = 8.f + 85.f * role;
        const float sx = role == 0 ? 2.4f : 1.58f, sy = role == 0 ? 3.95f : 3.48f;
        const char *label = "Bebidas";
        if (!caption(189.f, y, role, sx, sy, 370.f, label, label, 1) ||
            !caption(610.f, y, role, sx, sy, 480.f, label, u8"Напитки", 1) ||
            !caption(1055.f, y, role, sx, sy, 412.f, label, u8"Café 42", 1))
            return false;
    }
    for (unsigned i = 0; i < 15; ++i) {
        const LONG x = LONG(i % 5) * 250 + 15, y = 366 + LONG(i / 5) * 88;
        D3DRECT rect{x, y, x + 242, y + 80};
        if (FAILED(device->Clear(1, &rect, D3DCLEAR_TARGET, i == 7 ? 0xffb3a936 : 0xffa4a19e, 1, 0)) ||
            !caption(x + 121.f, y + 13.f, 1, .58f, 1.19f, 240.f, original[i], cells[i], 2))
            return false;
    }
    return caption(636.f, 640.f, 3, 1.15f, 1.83f, 410.f, "Pagina 0", u8"страница 0", 1);
}
}
bool previewGrid(IDirect3DDevice9 *d, const char *const *original, const char *const *cells) {
    PreviewFonts f;
    bool ok = f.ready(d, -24) && previewGridText(d, original, cells);
    f.reset();
    sur::sur_reset(d);
    return ok;
}
