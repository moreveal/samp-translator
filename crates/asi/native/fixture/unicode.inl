// Hidden DX9 fixture. The real text adapters receive observed font state,
// a borrowed device and a counting CFont callback. No game memory is used.
namespace {
struct FontProbe {
    unsigned flushes = 0, boxes = 0;
    bool valid = true;
};
thread_local FontProbe probeFont;

void __cdecl fontFlush() { ++probeFont.flushes; }
void __cdecl fontSpacing(float x, float y, char *value) {
    probeFont.valid &= x == 28.f && y == 12.f && !strcmp(value, "_~n~_");
    ++probeFont.boxes;
}

bool checkGtaText(IDirect3DDevice9 *d) {
    probeFont = {};
    std::array<unsigned char, 64> details{};
    unsigned palette[12]{};
    palette[1] = 0xffc7ea77;
    palette[4] = 0xfff9eee8;
    palette[11] = 0xff6ec8ff;
    const FontCall font{details.data(), palette, d, 1024, 540, fontFlush};
    auto set = [&](size_t offset, auto v) { memcpy(details.data() + offset, &v, sizeof(v)); };
    set(0, 0xfff9eee8u);
    set(4, .76f);
    set(8, 1.65f);
    set(40, 1000.f);
    set(44, 940.f);
    set(48, 24.f);
    set(55, 0xd0000000u);
    details[29] = 1;
    const char *row = u8"Atlas ~g~车站~s~  42 · سلام  नमस्ते~n~~y~Вокзал ~s~東京  한글   "
                      u8"👩‍🚀";
    const auto len = unsigned(strlen(row));
    for (unsigned role = 0; role < 4; ++role) {
        details[52] = role % 2;
        details[53] = role == 2 ? 2 : role == 3 ? 1 : 0;
        details[25] = role == 1;
        details[26] = role == 2;
        details[27] = role == 0;
        details[54] = role == 1 ? 2 : 0;
        details[59] = details[60] = role == 1 ? 0 : 1;
        const float x = role == 1 ? 512.f : role == 2 ? 990.f : 28.f;
        const float y = role == 3 ? 292.f : 12.f + 72.f * role;
        const auto unchanged = details;
        const auto mode = role == 3 ? 3u : role == 1 ? 1u : 2u;
        const auto source = role % 2;
        if (paintGta(font, row, len, x, y, 0, source, 0) != 2 || probeFont.flushes != role ||
            paintGta(font, row, len, x, y, mode, source, 0, fontSpacing) != 2 || details != unchanged ||
            probeFont.flushes != role + 1)
            return false;
    }
    const char *title = u8"Market · Магазин · 商店";
    const auto n = unsigned(strlen(title));
    if (paintGta(font, title, n, 28, 310, 2, 2, 2) || paintGta(font, row, len, 28, 310, 2, 2, 250) ||
        paintGta(font, title, n, 28, 310, 2, 2, 180) != 1)
        return false;
    details[27] = 1;
    if (paintGta(font, "\xff", 1, 28, 12, 2, 0, 0, fontSpacing) || paintGta(font, title, n, 28, 12, 2, 0, 0))
        return false;
    set(4, -.4f);
    if (paintGta(font, title, n, 28, 12, 2, 0, 0, fontSpacing))
        return false;
    set(4, .74f);
    set(12, .5f);
    return !paintGta(font, title, n, 28, 12, 2, 0, 0, fontSpacing) && probeFont.valid &&
           probeFont.boxes == 1 && probeFont.flushes == 5;
}

bool checkClientText(IDirect3DDevice9 *d, PreviewFonts &f) {
    void *wrapper[] = {*static_cast<void ***>(f.font), f.font};
    void *fm[] = {wrapper, nullptr, f.font};
    auto manager = fm;
    auto batch = f.batch;
    std::array<unsigned char, 25600> sample{};
    memcpy(sample.data() + fonts, &manager, 4);
    memcpy(sample.data() + sprite, &batch, 4);
    memcpy(sample.data() + device, &d, 4);
    Item item;
    item.parts = {{0xfdfdfd, L"Ticket  车站  س"}, {0xff8844, L"لا"}, {0x8dd6ff, L"م  42"}};
    item.colored = L"{FDFDFD}Ticket  车站  س{FF8844}لا{8DD6FF}م  42";
    const char *cell = u8"{FDFDFD}Ticket  车站  س{FF8844}لا{8DD6FF}م  42";
    const wchar_t *plain = L"Ticket  车站  سلام  42";
    RECT measured{}, ascii{}, trailing{};
    if (bundledWide(f.font, batch, L"stock", 5, &ascii, DT_CALCRECT, 0xffffffff) ||
        !measureWide(f.font, plain, int(wcslen(plain)), measured, 0xffffffff) ||
        !measureWide(f.font, L"车站  ", 4, trailing, 0xffffffff) ||
        !measureWide(f.font, L"车站", 2, ascii, 0xffffffff) || trailing.right <= ascii.right)
        return false;
    LONG chatWidth = 0;
    int cellWidth = 0;
    RECT rect{28, 368, 980, 408};
    DWORD color = 0xfffdfdfd;
    if (!paint(sample.data(), item, rect, color, chatWidth) || chatWidth != measured.right)
        return false;
    OffsetRect(&rect, 0, 52);
    if (!drawRuns(f.font, f.font, batch, cell, int(strlen(cell)), rect, DT_SINGLELINE, color, 0, nullptr,
                  false, &cellWidth) ||
        cellWidth != chatWidth ||
        !drawRuns(f.font, f.font, batch, cell, int(strlen(cell)), rect, DT_SINGLELINE, color, 0, nullptr,
                  false))
        return false;
    OffsetRect(&rect, 0, 52);
    return bundledWide(f.font, batch, item.colored.data(), int(item.colored.size()), &rect,
                       DT_SINGLELINE | DT_NOCLIP, 0xffffffff, true) > 0;
}
} // namespace

#include "grid.inl"
#include "page.inl"

bool previewUnicode(IDirect3DDevice9 *d) {
    PreviewFonts f;
    // The real client already owns D3DX before its first text submission.
    // Give the offline device that same lifetime, including the GTA pass.
    bool ok = f.ready(d, -24) && checkGtaText(d);
    if (ok) {
        auto methods = *static_cast<void ***>(f.batch);
        auto begin = reinterpret_cast<HRESULT(WINAPI *)(void *, DWORD)>(methods[8]);
        auto end = reinterpret_cast<HRESULT(WINAPI *)(void *)>(methods[11]);
        ok = SUCCEEDED(begin(f.batch, 16));
        if (ok) {
            ok = checkClientText(d, f);
            ok = SUCCEEDED(end(f.batch)) && ok;
        }
    }
    f.reset();
    sur::sur_reset(d);
    return ok;
}
