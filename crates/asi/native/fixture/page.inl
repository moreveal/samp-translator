// Translate the visible portion of a 2560 x 1440 viewport to a local capture.
// Live values are already in device space when the game's CFont is called.
namespace {
bool paintPage(IDirect3DDevice9 *device, const char *const *source, const char *const *visible,
               bool fractional) {
    std::array<unsigned char, 64> details{};
    unsigned palette[12]{};
    palette[4] = 0xffe1e1e1;
    auto set = [&](size_t offset, auto v) { memcpy(details.data() + offset, &v, sizeof(v)); };
    set(0, palette[4]);
    set(55, 0xff000000u);
    details[29] = details[25] = 1;
    const FontCall font{details.data(), palette, device, 2560, 1440, fontFlush};
    auto label = [&](unsigned slot, float x, float y, unsigned role, float sx, float sy, float wrap,
                     unsigned char edge, int lines) {
        details[52] = role % 2;
        details[53] = role == 2 ? 2 : role == 3 ? 1 : 0;
        details[59] = details[60] = edge;
        set(4, sx);
        set(8, sy);
        set(44, wrap);
        char resolved[4097];
        if (!prepareDraw(source[slot], source[slot], visible[slot], nullptr, resolved))
            return false;
        const auto saved = details;
        probeFont = {};
        const auto size = unsigned(strlen(resolved));
        const int count = paintGta(font, resolved, size, x, y, 0, 0, 0.f);
        if (count != lines || probeFont.flushes || details != saved) {
            std::fprintf(stderr, "Page slot %u produced %d lines, expected %d\n", slot, count, lines);
            return false;
        }
        return paintGta(font, resolved, size, x, y, 2, 0, 0.f, fontSpacing, source[slot]) == count &&
               probeFont.flushes == 1 && !probeFont.boxes && details == saved;
    };
    // A negative shadow is directional. An outline is symmetric. Both
    // must fit the normal device budget, including the signed byte limit.
    for (int distance = -128; distance <= 127; ++distance) {
        const auto effect = static_cast<unsigned char>(distance);
        if (fontDistance(effect) != float(distance))
            return false;
        details[52] = 1;
        set(4, .7f);
        set(8, 1.197321f);
        set(44, 240.f);
        for (const bool shadow : {false, true}) {
            details[54] = shadow ? effect : 0;
            details[59] = details[60] = shadow ? 0 : effect;
            const auto saved = details;
            if (paintGta(font, "A", 1, 12.f, 12.f, 0, 0, 0.f) != 1 || details != saved)
                return false;
        }
    }
    details[54] = 0;
    details[59] = details[60] = 255;
    // Real drawing of wide passes and expanded controls in this private
    // target. Clear the scratch area before capturing the product grid.
    if (!fractional) {
        char resolved[4097];
        auto expand = [](char *key) {
            if (!strcmp(key, "~k~~PED_SPRINT~"))
                memcpy(key, "LSHIFT", 7);
        };
        if (!prepareDraw("~g~Agua ~u~ ~k~~PED_SPRINT~~n~$815", "~g~Agua ~u~ LSHIFT~n~$815",
                         u8"~g~Вода ~u~ ~k~~PED_SPRINT~~n~$815", expand, resolved, nullptr, 0.f) ||
            strcmp(resolved, u8"~g~Вода ~u~ LSHIFT~n~$815") ||
            paintGta(font, resolved, unsigned(strlen(resolved)), 600, 350, 2, 0, 0.f) != 2)
            return false;
        for (const int distance : {-128, -65, 65, 127}) {
            for (const bool shadow : {false, true}) {
                details[54] = shadow ? static_cast<unsigned char>(distance) : 0;
                details[59] = details[60] = shadow ? 0 : static_cast<unsigned char>(distance);
                if (paintGta(font, "A", 1, 600, 350, 2, 0, 0.f) != 1)
                    return false;
            }
        }
        details[54] = 0;
        if (FAILED(device->Clear(0, nullptr, D3DCLEAR_TARGET, 0xff161519, 1, 0)))
            return false;
    }
    if (!label(0, 636.f, 1.f, 0, 2.4f, 3.95f, 750.f, 1, 1))
        return false;
    for (unsigned i = 0; i < 15; ++i) {
        const LONG x = LONG(i % 5) * 250 + 15, y = 81 + LONG(i / 5) * 193;
        D3DRECT rect{x, y, x + 242, y + 183};
        const auto bg = i == 7 ? 0xffb3a936 : 0xffa4a19e;
        // Both views have the same nearest device pixels. In the second,
        // keep the fractional phases recorded at the client font boundary.
        constexpr float offsets[] = {-.31433f, -.45721f, .40002f};
        const float ax = x + 121.f + (fractional ? -.5f : 0.f);
        const float ay = y + 125.f + (fractional ? offsets[i / 5] : 0.f);
        if (FAILED(device->Clear(1, &rect, D3DCLEAR_TARGET, bg, 1, 0)) ||
            !label(i + 1, ax, ay, 1, .7f, 1.197321f, 240.f, 0xff, 2))
            return false;
    }
    return label(16, 636.f, 665.f, 3, 1.15f, 1.83f, 410.f, 1, 1);
}
}
extern "C" bool st_check_binding_cells() {
    KeyRun keys;
    char out[64]{};
    Expand expand = [](char *key) { memcpy(key, "\x87 2", 4); };
    if (!resolve("~g~~k~~A~ ~k~~B~", out, expand, &keys) || !keys.used ||
        strcmp(out,"~g~X 2 X 2") || keys.bytes[3] != 0x87 || keys.bytes[7] != 0x87 ||
        keys.bytes[4] != ' ' || keys.bytes[5] != '2' || keys.bytes[6] != 0 ||
        keys.append("Z", 1, out, 4096) || keys.append("\t", 1, out, 0))
        return false;
    KeyRun control;
    return control.append("~u~", 3, out, 0) && !control.used &&
        !control.append("~", 1, out, 0) && fontSlot(0x87, 1) == 103 &&
        fontSlot(0x87, 2) == 188 && fontSlot('_', 3) == 0 && fontSlot('!',3) == 208;
}

bool previewBindings(IDirect3DDevice9 *device, const char *raw, const char *translated,
                     const char *const *caps, char *visible, const unsigned char *sheet) {
    static thread_local const char *const *bindings;
    bindings = caps;
    Expand expand = [](char *key) {
        constexpr const char *names[] = {"~k~~GO_FORWARD~", "~k~~GO_BACK~", "~k~~GO_LEFT~",
                                         "~k~~GO_RIGHT~", "~k~~PED_SPRINT~"};
        for (unsigned i = 0; i < 5; ++i) {
            if (!strcmp(key, names[i]) && strlen(bindings[i]) < 128) {
                memcpy(key, bindings[i], strlen(bindings[i]) + 1);
                return;
            }
        }
        key[0] = 0;
    };
    char current[4097], candidate[4097];
    KeyRun keys;
    const bool ready = resolve(raw, current, expand) &&
        !prepareDraw(raw, "stale", translated, expand, candidate, nullptr, 0.f, &keys) &&
        prepareDraw(raw, current, translated, expand, candidate, nullptr, 0.f, &keys);
    bindings = nullptr;
    if (!ready)
        return false;
    const auto len = unsigned(strlen(candidate));
    if (!keys.used) return false;
    for (unsigned i = 0; i < len; ++i)
        visible[i] = keys.bytes[i] ? char(keys.bytes[i]) : candidate[i];
    visible[len] = 0;
    FontSheet local{};
    memcpy(local.widths, sheet, 210);
    const auto w = field<unsigned short>(sheet,210), h = field<unsigned short>(sheet,212);
    const auto format = field<D3DFORMAT>(sheet,214);
    if (FAILED(device->CreateTexture(w,h,1,0,format,D3DPOOL_MANAGED,&local.texture,nullptr)))
        return false;
    D3DLOCKED_RECT lock;
    if (FAILED(local.texture->LockRect(0,&lock,nullptr,0))) {
        local.texture->Release();
        return false;
    }
    for (unsigned row = 0; row < h/4; ++row)
        memcpy(static_cast<unsigned char *>(lock.pBits)+row*lock.Pitch, sheet+218+row*w*4, w*4);
    local.texture->UnlockRect(0);
    PreviewFonts fonts;
    probeFont = {};
    std::array<unsigned char, 64> details{};
    unsigned palette[12]{};
    auto set = [&](size_t offset, auto v) { memcpy(details.data() + offset, &v, sizeof(v)); };
    set(0, 0xffe1e1e1u);
    set(4, 1.35f);
    set(8, 2.1f);
    set(40, 545.f);
    details[29] = details[52] = 1;
    const FontCall font{details.data(), palette, device, 1920, 1080, fontFlush, &keys, &local};
    const int lines = fonts.ready(device, -24) ?
        paintGta(font, candidate, len, 12.f, 10.f, 0, 0, 0.f) : 0;
    const bool ok = lines > 0 && lines <= 8 && !probeFont.flushes &&
        paintGta(font, candidate, len, 12.f, 10.f, 2, 0, 0.f) == lines && probeFont.flushes == 1;
    local.texture->Release();
    fonts.reset();
    sur::sur_reset(device);
    return ok;
}

bool previewPage(IDirect3DDevice9 *device, const char *const *source, const char *const *visible,
               bool fractional) {
    PreviewFonts fonts;
    const bool ok = fonts.ready(device, -24) && paintPage(device, source, visible, fractional);
    fonts.reset();
    sur::sur_reset(device);
    return ok;
}
