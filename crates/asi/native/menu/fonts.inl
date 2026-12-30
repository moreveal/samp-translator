// Only the translator's ImGui context owns these fonts. The client and
// replacement chat manage their own textures.
ImFont *heading = nullptr;
constexpr char productName[] = "SAMP Translator";
#include "menu_han.h"

enum Script : unsigned {
    ExtendedLatin = 1, Cyrillic = 2, Hebrew = 4, Arabic = 8,
    Korean = 16, Chinese = 32, ChineseMenu = 64, ExtendedCyrillic = 128
};

unsigned languageScripts(const char *code) {
    if (!strcmp(code, "RU") || !strcmp(code, "UK") || !strcmp(code, "BE") || !strcmp(code, "BG"))
        return Cyrillic;
    if (!strcmp(code, "SR")) return Cyrillic | ExtendedLatin;
    if (!strcmp(code, "PL") || !strcmp(code, "RO") || !strcmp(code, "FR")) return ExtendedLatin;
    if (!strcmp(code, "HE")) return Hebrew;
    if (!strcmp(code, "AR")) return Arabic;
    if (!strcmp(code, "KO")) return Korean;
    if (!strcmp(code, "ZH")) return Chinese;
    return 0;
}

struct UiGlyphs {
    unsigned scripts;
    // Mixed rows can contain letters outside either selected language.
    // Never load a whole extra East Asian script for a name or a short span.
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
            else if (!(scripts & Korean) && ((c >= 0x1100 && c <= 0x11ff) || (c >= 0x3130 && c <= 0x318f) ||
                                            (c >= 0xac00 && c <= 0xd7a3)))
                hangul.push_back(ImWchar(c));
            else if (!(scripts & Chinese) && ((c >= 0x3000 && c <= 0x30ff) || (c >= 0x31f0 && c <= 0x31ff) ||
                                              (c >= 0x3400 && c <= 0x9fff) || (c >= 0xff00 && c <= 0xffef)))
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

bool buildFonts(ImFontAtlas &atlas, const std::string &dir, const char *hanFile, const UiGlyphs &glyphs) {
    atlas.Clear();
    const unsigned scripts = glyphs.scripts;
    atlas.TexDesiredWidth = hanFile && (scripts & Chinese) ? 4096 : 0;
    static const ImWchar common[] = {0x20, 0xff, 0x2000, 0x206f, 0x2190, 0x2193, 0};
    static const ImWchar extended[] = {0x100, 0x24f, 0};
    static const ImWchar cyrillic[] = {0x400, 0x45f, 0x490, 0x491, 0};
    static const ImWchar extraCyrillic[] = {0x460, 0x52f, 0};
    static const ImWchar hangul[] = {0x1100, 0x11ff, 0x3130, 0x318f, 0xac00, 0xd7a3, 0};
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
    auto file = dir + "seguisb.ttf";
    if (GetFileAttributesA(file.c_str()) == INVALID_FILE_ATTRIBUTES)
        file = dir + "arialbd.ttf";
    if (!atlas.AddFontFromFileTTF(file.c_str(), 17.5f, &cfg, body.Data))
        atlas.AddFontDefault();
    auto titleFile = file;
    // Use Windows Settings and Refresh glyphs without bundling a font.
    static const ImWchar refresh[] = {0xe713, 0xe713, 0xe72c, 0xe72c, 0xe890, 0xe890, 0xed1a, 0xed1a, 0};
    for (auto icons : {"SegoeIcons.ttf", "segmdl2.ttf"}) {
        file = dir + icons;
        ImFontConfig icon;
        icon.MergeMode = true;
        if (GetFileAttributesA(file.c_str()) != INVALID_FILE_ATTRIBUTES &&
            atlas.AddFontFromFileTTF(file.c_str(), 16, &icon, refresh))
            break;
    }
    cfg.MergeMode = true;
    cfg.OversampleH = cfg.OversampleV = 1;
    ImVector<ImWchar> extraKo, extraZh;
    file = dir + "malgun.ttf";
    if (((scripts & Korean) || !glyphs.hangul.empty()) && GetFileAttributesA(file.c_str()) != INVALID_FILE_ATTRIBUTES) {
        if (!(scripts & Korean))
            addVisibleRanges(extraKo, glyphs.hangul);
        atlas.AddFontFromFileTTF(file.c_str(), 16, &cfg, scripts & Korean ? hangul : extraKo.Data);
    }
    static const ImWchar hebrew[] = {0x590, 0x5ff, 0xfb1d, 0xfb4f, 0};
    static const ImWchar arabic[] = {0x600, 0x6ff, 0xfb50, 0xfdff, 0xfe70, 0xfeff, 0};
    static const ImWchar rtl[] = {0x590, 0x6ff, 0xfb1d, 0xfdff, 0xfe70, 0xfeff, 0};
    file = dir + "arial.ttf";
    if ((scripts & (Hebrew | Arabic)) && GetFileAttributesA(file.c_str()) != INVALID_FILE_ATTRIBUTES) {
        auto ranges = !(scripts & Hebrew) ? arabic : !(scripts & Arabic) ? hebrew : rtl;
        atlas.AddFontFromFileTTF(file.c_str(), 17, &cfg, ranges);
    }
    if (hanFile) {
        auto ranges = scripts & Chinese ? atlas.GetGlyphRangesChineseFull() : menuHanRanges;
        if (!glyphs.han.empty()) {
            addVisibleRanges(extraZh, glyphs.han, scripts & ChineseMenu ? menuHanRanges : nullptr);
            ranges = extraZh.Data;
        }
        if (!atlas.AddFontFromFileTTF(hanFile, 16, &cfg, ranges))
            return false;
    }
    cfg.MergeMode = false;
    cfg.OversampleH = 3;
    cfg.OversampleV = 2;
    // The larger face draws only the fixed product name.
    builder.Clear();
    builder.AddText(productName);
    builder.BuildRanges(&title);
    heading = atlas.AddFontFromFileTTF(titleFile.c_str(), 21, &cfg, title.Data);
    if (!heading)
        heading = atlas.Fonts[0];
    if (!atlas.Build() || !atlas.TexPixelsAlpha8)
        return false;

    // Keep the alpha mask for fast device resets. ClearInputData() in
    // ImGui 1.90.9 also drops the custom rectangles used by the software
    // cursor, so free only the owned files and forget the borrowed ranges.
    for (auto &input : atlas.ConfigData) {
        if (input.FontDataOwnedByAtlas) {
            IM_FREE(input.FontData);
            input.FontData = nullptr;
            input.FontDataSize = 0;
        }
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
    char path[MAX_PATH] = {};
    GetWindowsDirectoryA(path, MAX_PATH);
    auto dir = std::string(path) + "\\Fonts\\";
    menuHanAvailable = false;
    if ((glyphs.scripts & (Chinese | ChineseMenu)) || !glyphs.han.empty()) {
        for (auto name : {"msyh.ttc", "simsun.ttc", "malgun.ttf"}) {
            const auto file = dir + name;
            if (GetFileAttributesA(file.c_str()) == INVALID_FILE_ATTRIBUTES ||
                !buildFonts(atlas, dir, file.c_str(), glyphs))
                continue;
            menuHanAvailable = coversMenuHan(*atlas.Fonts[0]);
            if (menuHanAvailable || !(glyphs.scripts & ChineseMenu) || (glyphs.scripts & Chinese))
                return true;
        }
    }
    return buildFonts(atlas, dir, nullptr, glyphs);
}

// Retry with just the visible East Asian characters if the full atlas
// cannot be uploaded. A new selection or device reset can try full coverage.
unsigned compactScripts = 0;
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

bool uploadFonts(ImFontAtlas &atlas, unsigned scripts, bool failLock) {
    if (atlas.TexID)
        return true;

    const int width = atlas.TexWidth, height = atlas.TexHeight;
    IDirect3DTexture9 *texture = nullptr;
    if (atlas.TexPixelsAlpha8 && width > 0 && height > 0 &&
        SUCCEEDED(device->CreateTexture(width, height, 1, D3DUSAGE_DYNAMIC, D3DFMT_A8R8G8B8,
                                        D3DPOOL_DEFAULT, &texture, nullptr)) && texture) {
        D3DLOCKED_RECT locked{};
        if (!failLock && SUCCEEDED(texture->LockRect(0, &locked, nullptr, 0))) {
            const bool writable = locked.pBits && locked.Pitch >= width * 4;
            if (writable) {
                // Every glyph is white with eight bits of coverage. Keep
                // that exact coverage and respect driver padding per row.
                const auto *mask = atlas.TexPixelsAlpha8;
                for (int y = 0; y < height; ++y) {
                    auto *row = reinterpret_cast<DWORD *>(static_cast<BYTE *>(locked.pBits) +
                                                          size_t(y) * locked.Pitch);
                    for (int x = 0; x < width; ++x)
                        row[x] = 0x00ffffffu | (DWORD(*mask++) << 24);
                }
            }
            if (SUCCEEDED(texture->UnlockRect(0)) && writable) {
                atlas.SetTexID(texture);
                return true;
            }
        }
        texture->Release();
    }
    // Never queue an untextured draw for EndScene.
    ui_font_upload_failed();
    if (scripts & (Korean | Chinese))
        compactScripts = scripts;
    return false;
}
