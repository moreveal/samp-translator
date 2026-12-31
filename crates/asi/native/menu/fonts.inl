// Only the translator's ImGui context owns these fonts. The client and
// replacement chat manage their own textures.
ImFont *heading = nullptr;
constexpr char productName[] = "SAMP Translator";
#include "menu_han.h"

enum Script : unsigned {
    ExtendedLatin = 1, Cyrillic = 2, Hebrew = 4, Arabic = 8,
    ChineseMenu = 16, ExtendedCyrillic = 32
};

unsigned languageScripts(const char *code) {
    if (!strcmp(code, "RU") || !strcmp(code, "UK") || !strcmp(code, "BE") || !strcmp(code, "BG"))
        return Cyrillic;
    if (!strcmp(code, "SR")) return Cyrillic | ExtendedLatin;
    if (!strcmp(code, "PL") || !strcmp(code, "RO") || !strcmp(code, "FR")) return ExtendedLatin;
    if (!strcmp(code, "HE")) return Hebrew;
    if (!strcmp(code, "AR")) return Arabic;
    return 0;
}

struct UiGlyphs {
    unsigned scripts;
    // Both selected and incidental East Asian text use the visible glyphs.
    // Static Chinese UI strings are covered separately by menuHanRanges.
    std::vector<ImWchar> hangul, han;

    void includeText(const std::string &text) {
        for (auto p = text.data(), end = p + text.size(); p < end && *p;) {
            if (static_cast<unsigned char>(*p) < 0x80) {
                ++p;
                continue;
            }
            unsigned c;
            p += ImTextCharFromUtf8(&c, p, end);
            if (c < 0x100) continue;
            if (c <= 0x24f) scripts |= ExtendedLatin;
            else if (c >= 0x400 && c <= 0x52f) {
                scripts |= Cyrillic;
                if (c > 0x45f && c != 0x490 && c != 0x491) scripts |= ExtendedCyrillic;
            } else if ((c >= 0x590 && c <= 0x5ff) || (c >= 0xfb1d && c <= 0xfb4f)) scripts |= Hebrew;
            else if ((c >= 0x600 && c <= 0x6ff) || (c >= 0xfb50 && c <= 0xfdff) ||
                     (c >= 0xfe70 && c <= 0xfeff)) scripts |= Arabic;
            else if ((c >= 0x1100 && c <= 0x11ff) || (c >= 0x3130 && c <= 0x318f) ||
                     (c >= 0xac00 && c <= 0xd7a3))
                hangul.push_back(ImWchar(c));
            else if ((c >= 0x3000 && c <= 0x30ff) || (c >= 0x31f0 && c <= 0x31ff) ||
                     (c >= 0x3400 && c <= 0x9fff) || (c >= 0xff00 && c <= 0xffef) || c == 0xfffd)
                han.push_back(ImWchar(c));
        }
        // Reordering a row or repeating a character needs no new texture.
        for (auto letters : {&hangul, &han}) {
            if (letters->size() < 2) continue;
            std::sort(letters->begin(), letters->end());
            letters->erase(std::unique(letters->begin(), letters->end()), letters->end());
        }
    }

    bool operator==(const UiGlyphs &other) const {
        return scripts == other.scripts && hangul == other.hangul && han == other.han;
    }
};

void addVisibleRanges(ImVector<ImWchar> &ranges, const std::vector<ImWchar> &letters,
                      const ImWchar *base = nullptr) {
    ImFontGlyphRangesBuilder builder;
    if (base) builder.AddRanges(base);
    for (auto c : letters) builder.AddChar(c);
    builder.BuildRanges(&ranges);
}

ImFont *addFace(ImFontAtlas &atlas, const system_font::Blob *face, float size,
                const ImFontConfig &cfg, const ImWchar *ranges) {
    if (!face || face->size <= 100)
        return nullptr;
    // ImGui 1.90.9 copies unowned input on AddFont. Register without a
    // copy, then revoke ownership before the atlas can clear the mapping.
    IM_ASSERT(cfg.FontDataOwnedByAtlas);
    auto font = atlas.AddFontFromMemoryTTF(const_cast<void *>(face->data), int(face->size), size, &cfg, ranges);
    if (font)
        atlas.ConfigData.back().FontDataOwnedByAtlas = false;
    return font;
}

namespace book {
// IDs 0..8 are persisted in commands.json. Keep their order across font changes.
enum class Icon : unsigned {
    Folder, Wallet, Message, Car, Home, People, Case, Pin, Star,
    Book, Back, Search, Close, Plus, Pencil, Trash, Tick, Down, Right,
    Connections, Arrow, Language, Settings, Insert, Lock, Fold, Expand, Restore, None
};
constexpr ImWchar symbols[] = {
    0xe8b7, 0xe8c7, 0xe8bd, 0xe804, 0xe80f, 0xe716, 0xe821, 0xe707, 0xe734,
    0xe82d, 0xe72b, 0xe721, 0xe711, 0xe710, 0xe70f, 0xe74d, 0xe8fb, 0xe96e, 0xe970,
    0xe71b, 0xe72a, 0xf2b7, 0xe713, 0xe97a, 0xe72e, 0xe700, 0xe8fd, 0xe7a7
};
static_assert(IM_ARRAYSIZE(symbols) == unsigned(Icon::None));
}

bool buildFonts(ImFontAtlas &atlas, const system_font::Blob *hanFace, const UiGlyphs &glyphs) {
    atlas.Clear();
    const unsigned scripts = glyphs.scripts;
    static const ImWchar common[] = {0x20, 0xff, 0x2000, 0x206f, 0x2190, 0x2193, 0};
    static const ImWchar extended[] = {0x100, 0x24f, 0};
    static const ImWchar cyrillic[] = {0x400, 0x45f, 0x490, 0x491, 0};
    static const ImWchar extraCyrillic[] = {0x460, 0x52f, 0};
    ImFontGlyphRangesBuilder builder;
    ImVector<ImWchar> body, title;
    builder.AddRanges(common);
    if (scripts & ExtendedLatin) builder.AddRanges(extended);
    if (scripts & Cyrillic) builder.AddRanges(cyrillic);
    if (scripts & ExtendedCyrillic) builder.AddRanges(extraCyrillic);
    builder.BuildRanges(&body);
    ImFontConfig cfg;
    cfg.OversampleH = 3;
    cfg.OversampleV = 2;
    cfg.RasterizerMultiply = 1.13f;
    system_font::File bodyFile, fallback, icons, iconFallback, korean, rtlFile;
    auto face = bodyFile.open(L"seguisb.ttf");
    if (!face) face = fallback.open(L"arialbd.ttf");
    if (!addFace(atlas, face, 17.5f, cfg, body.Data))
        atlas.AddFontDefault();
    // Merge only the system icons used by this UI.
    builder.Clear();
    for (auto code : book::symbols) builder.AddChar(code);
    builder.AddChar(0xe72c); // Refresh
    builder.AddChar(0xe890); // Show
    builder.AddChar(0xed1a); // Hide
    ImVector<ImWchar> iconRanges;
    builder.BuildRanges(&iconRanges);
    ImFontConfig icon;
    icon.MergeMode = true;
    icon.OversampleV = 2;
    icon.RasterizerMultiply = 1.15f;
    if (!addFace(atlas, icons.open(L"SegoeIcons.ttf"), 16, icon, iconRanges.Data))
        addFace(atlas, iconFallback.open(L"segmdl2.ttf"), 16, icon, iconRanges.Data);
    cfg.MergeMode = true;
    cfg.OversampleH = cfg.OversampleV = 1;
    ImVector<ImWchar> extraKo, extraZh;
    if (!glyphs.hangul.empty()) {
        addVisibleRanges(extraKo, glyphs.hangul);
        addFace(atlas, korean.open(L"malgun.ttf"), 16, cfg, extraKo.Data);
    }
    static const ImWchar hebrew[] = {0x590, 0x5ff, 0xfb1d, 0xfb4f, 0};
    static const ImWchar arabic[] = {0x600, 0x6ff, 0xfb50, 0xfdff, 0xfe70, 0xfeff, 0};
    static const ImWchar rtl[] = {0x590, 0x6ff, 0xfb1d, 0xfdff, 0xfe70, 0xfeff, 0};
    if (scripts & (Hebrew | Arabic)) {
        auto ranges = !(scripts & Hebrew) ? arabic : !(scripts & Arabic) ? hebrew : rtl;
        addFace(atlas, rtlFile.open(L"arial.ttf"), 17, cfg, ranges);
    }
    if (hanFace) {
        addVisibleRanges(extraZh, glyphs.han, scripts & ChineseMenu ? menuHanRanges : nullptr);
        if (!addFace(atlas, hanFace, 16, cfg, extraZh.Data))
            return false;
    }
    cfg.MergeMode = false;
    cfg.OversampleH = 3;
    cfg.OversampleV = 2;
    // Keep the larger face limited to fixed titles. Han uses the merged face.
    builder.Clear();
    builder.AddText(productName);
    for (auto &row : bookTitles)
        for (int i = 0; i < 3; ++i)
            builder.AddText(row[i]);
    builder.BuildRanges(&title);
    heading = addFace(atlas, face, 21, cfg, title.Data);
    if (!heading)
        heading = atlas.Fonts[0];
    if (!atlas.Build() || !atlas.TexPixelsAlpha8)
        return false;

    // Keep the alpha mask for fast device resets. ClearInputData() in
    // ImGui 1.90.9 also drops the custom rectangles used by the software
    // cursor. Detach all borrowed ranges and files before unmapping.
    for (auto &input : atlas.ConfigData) {
        if (input.FontDataOwnedByAtlas)
            IM_FREE(input.FontData);
        input.FontData = nullptr;
        input.FontDataSize = 0;
        input.GlyphRanges = nullptr;
    }
    return true;
}

bool coversMenuHan(const ImFont &font) {
    // The generator emits one range per codepoint.
    for (auto range = menuHanRanges; *range; range += 2)
        if (!font.FindGlyphNoFallback(*range))
            return false;
    return true;
}

bool fonts(IDirect3DDevice9 *d, ImFontAtlas &atlas, const UiGlyphs &glyphs) {
    D3DCAPS9 caps{};
    constexpr DWORD restricted = D3DPTEXTURECAPS_POW2 | D3DPTEXTURECAPS_NONPOW2CONDITIONAL | D3DPTEXTURECAPS_SQUAREONLY;
    atlas.Flags = SUCCEEDED(d->GetDeviceCaps(&caps)) && !(caps.TextureCaps & restricted)
                    ? ImFontAtlasFlags_NoPowerOfTwoHeight : ImFontAtlasFlags_None;
    menuHanAvailable = false;
    if ((glyphs.scripts & ChineseMenu) || !glyphs.han.empty()) {
        for (auto name : {L"msyh.ttc", L"simsun.ttc", L"malgun.ttf"}) {
            system_font::File file;
            auto face = file.open(name);
            if (!face || !buildFonts(atlas, face, glyphs))
                continue;
            menuHanAvailable = coversMenuHan(*atlas.Fonts[0]);
            if (menuHanAvailable || !(glyphs.scripts & ChineseMenu))
                return true;
        }
    }
    return buildFonts(atlas, nullptr, glyphs);
}

UiGlyphs loadedGlyphs{};

unsigned selectedScripts(int mode, int menuLocale) {
    unsigned scripts = 0;
    if (mode) {
        const auto &active = routes[mode];
        scripts = languageScripts(codes[active.src]) | languageScripts(codes[active.dst]);
    }
    if (menuLocale == 0 || menuLocale == 2) scripts |= Cyrillic;
    if (menuLocale == chineseLocale) scripts |= ChineseMenu;
    return scripts;
}

// The pinned DX9 backend's NewFrame only creates its font texture. Own
// that texture here so a reset never needs a second full-size CPU image.
// The backend still owns its vertex/index buffers and renders ImDrawCmds.
void invalidateUiObjects() {
    auto &atlas = *ImGui::GetIO().Fonts;
    if (auto *texture = static_cast<IDirect3DTexture9 *>(atlas.TexID)) {
        atlas.SetTexID(nullptr);
        texture->Release();
    }
    ImGui_ImplDX9_InvalidateDeviceObjects();
}

bool supportsFontLuminance() {
    D3DDEVICE_CREATION_PARAMETERS cp{};
    D3DDISPLAYMODE mode{};
    IDirect3D9 *api = nullptr;
    if (FAILED(device->GetCreationParameters(&cp)) || FAILED(device->GetDisplayMode(0, &mode)) ||
        FAILED(device->GetDirect3D(&api)) || !api)
        return false;
    const auto supported = api->CheckDeviceFormat(cp.AdapterOrdinal, cp.DeviceType, mode.Format,
        D3DUSAGE_DYNAMIC | D3DUSAGE_QUERY_FILTER, D3DRTYPE_TEXTURE, D3DFMT_A8L8);
    api->Release();
    return SUCCEEDED(supported);
}

// The mask has no color information. A8L8 samples as white RGB with the
// same eight bits of alpha. Keep the original format for older devices.
template<class Pixel>
bool uploadMask(ImFontAtlas &atlas, D3DFORMAT format, bool failLock) {
    const int width = atlas.TexWidth, height = atlas.TexHeight;
    IDirect3DTexture9 *texture = nullptr;
    if (FAILED(device->CreateTexture(width, height, 1, D3DUSAGE_DYNAMIC, format,
                                     D3DPOOL_DEFAULT, &texture, nullptr)) || !texture)
        return false;
    D3DLOCKED_RECT locked{};
    if (!failLock && SUCCEEDED(texture->LockRect(0, &locked, nullptr, 0))) {
        const bool writable = locked.pBits && locked.Pitch >= width * int(sizeof(Pixel));
        if (writable) {
            constexpr int shift = 8 * (sizeof(Pixel) - 1);
            constexpr DWORD white = (1u << shift) - 1;
            const auto *mask = atlas.TexPixelsAlpha8;
            for (int y = 0; y < height; ++y) {
                auto *row = reinterpret_cast<Pixel *>(static_cast<BYTE *>(locked.pBits) +
                                                      size_t(y) * locked.Pitch);
                for (int x = 0; x < width; ++x)
                    row[x] = Pixel(white | (DWORD(*mask++) << shift));
            }
        }
        if (SUCCEEDED(texture->UnlockRect(0)) && writable) {
            atlas.SetTexID(texture);
            return true;
        }
    }
    texture->Release();
    return false;
}

bool uploadFonts(ImFontAtlas &atlas, bool failLock) {
    if (atlas.TexID)
        return true;
    if (atlas.TexPixelsAlpha8 && atlas.TexWidth > 0 && atlas.TexHeight > 0 &&
        ((supportsFontLuminance() && uploadMask<WORD>(atlas, D3DFMT_A8L8, failLock)) ||
         uploadMask<DWORD>(atlas, D3DFMT_A8R8G8B8, failLock)))
        return true;
    // Never queue an untextured draw for EndScene.
    ui_font_upload_failed();
    return false;
}
