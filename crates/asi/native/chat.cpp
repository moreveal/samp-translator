#include "client.h"
#include "ui.h"
#include "input.h"

// Common packed SAMP-API layout for the verified profiles.
// Text snapshots own their storage. Font dispatch is bound to the device lifetime.
namespace {
template <class T> T field(const void *p, size_t offset) {
    T v{};
    std::memcpy(&v, static_cast<const unsigned char *>(p) + offset, sizeof(T));
    return v;
}
using Entry = int(__thiscall *)(void *, const char *, RECT, unsigned);
using Draw = void(__thiscall *)(void *);
using Cursor = void(__thiscall *)(void *, int, int);
Entry originalEntry = nullptr;
Draw originalDraw = nullptr, originalLost = nullptr;
unsigned char *base = nullptr;
constexpr size_t entries = 306, stride = 252, fonts = entries + 100 * stride;
constexpr size_t sprite = fonts + 4, device = fonts + 12, redraw = fonts + 56, height = fonts + 64;
static_assert(sizeof(void *) == 4 && redraw == 0x63da);
std::array<Hit, 100> hits{};
unsigned lastVersion = 0;
bool expectRecovery = false;
void *lastChat = nullptr;
bool ownsCursor = false;
void *cursorOwner = nullptr;
bool down = false;
void *game() { return field<void *>(base, api.game); }
int cursor(void *g) { return g ? field<int>(g, 0x61) : 0; }
void setCursor(void *g, int mode) { reinterpret_cast<Cursor>(base + api.setCursor)(g, mode, 0); }
using DrawTextWide = int(WINAPI *)(void *, void *, const wchar_t *, int, RECT *, DWORD, DWORD);
DrawTextWide wide(void *font) {
    // ID3DXFont::DrawTextW, paired with the DrawTextA slot used by the stock chat.
    return (*static_cast<DrawTextWide **>(font))[15];
}
int paint(void *chat, const Item &item, RECT rect, unsigned color, LONG &width, bool measureOnly = false) {
    auto fm = field<void *>(chat, fonts);
    auto batch = field<void *>(chat, sprite);
    if (!fm || !batch || item.parts.empty())
        return 0;
    auto wrapper = field<void *>(fm, 0);
    auto font = wrapper ? field<void *>(wrapper, 4) : nullptr;
    auto shadow = field<void *>(fm, 8);
    if (!font || !shadow)
        return 0;
    auto text = wide(font);
    auto shade = wide(shadow);
    if (!text || !shade)
        return 0;
    constexpr DWORD flags = DT_SINGLELINE | DT_NOCLIP;
    // R3 uses opaque RGB when the supplied color has no alpha byte.
    const DWORD alpha = (color & 0xff000000u) ? color & 0xff000000u : 0xff000000u;
    D3DVIEWPORT9 vp{};
    auto dev = field<IDirect3DDevice9 *>(chat, device);
    const bool large = dev && SUCCEEDED(dev->GetViewport(&vp)) && vp.Width > 1280;
    const bool native = originalEntry && !item.native.empty();
    int result = 0;
    LONG x = rect.left;
    for (const auto &part : item.parts) {
        const auto *s = part.text.c_str();
        int n = int(part.text.size());
        RECT box{};
        // DrawTextW excludes trailing spaces from DT_CALCRECT. Measure
        // with a sentinel so spacing around colour changes and numbers survives.
        if (part.text.back() == L' ') {
            RECT extra{};
            auto probe = part.text + L"M";
            if (!text(font, nullptr, probe.c_str(), n + 1, &box, DT_CALCRECT | DT_SINGLELINE, color))
                return result;
            text(font, nullptr, L"M", 1, &extra, DT_CALCRECT | DT_SINGLELINE, color);
            box.right -= extra.right;
        } else if (!text(font, nullptr, s, n, &box, DT_CALCRECT | DT_SINGLELINE, color))
            return result;
        if (native || measureOnly) {
            x += box.right - box.left;
            continue;
        }
        RECT r = rect;
        r.left = x;
        r.right = std::max(rect.right, x + box.right + 1);
        if (field<int>(chat, 8) == 2) {
            constexpr POINT outline[] = {{0, -1}, {0, 1}, {-1, 0}, {1, 0}};
            for (int radius = 1; radius <= (large ? 2 : 1); ++radius)
                for (auto delta : outline) {
                    RECT q = r;
                    OffsetRect(&q, radius * delta.x, radius * delta.y);
                    shade(shadow, batch, s, n, &q, flags, alpha);
                }
        }
        result = text(font, batch, s, n, &r, flags, alpha | (part.color & 0xffffff));
        x += box.right - box.left;
    }
    width = x - rect.left;
    if (measureOnly)
        return 0;
    return native ? originalEntry(chat, item.native.c_str(), rect, color) : result;
}
} // namespace

extern "C" void st_bind(void *module, Entry entry, Draw draw, Draw lost) {
    base = static_cast<unsigned char *>(module);
    inputBase = base;
    originalEntry = entry;
    originalDraw = draw;
    originalLost = lost;
}
extern "C" void chat_event(unsigned);
// Keep the client's own buffer intact. The direct path knows the slot from
// its address. Another renderer can pass a bounded temporary span instead.
static int __cdecl tryEntry(void *chat, const char *src, RECT rect, unsigned color, int length = -1) {
    if (!chat || !src || length >= 144 || length < -1)
        return 0;
    const auto offset = reinterpret_cast<uintptr_t>(src) - reinterpret_cast<uintptr_t>(chat) - entries;
    auto frame = current();
    if (!frame)
        return 0;
    unsigned slot = 100;
    const size_t n = length < 0 ? strnlen_s(src, 144) : size_t(length);
    if (!n || n >= 144)
        return 0;
    if (offset < stride * 100) {
        if (offset % stride != 32)
            return 0;
        slot = unsigned(offset / stride);
    } else {
        // Never translate a prefix, a partial run or another UI surface.
        for (unsigned i = 0; i < 100; i++) {
            const auto &s = frame->entries[i].raw;
            if (s.size() != n || memcmp(s.data(), src, n))
                continue;
            auto live = static_cast<const char *>(chat) + entries + i * stride + 32;
            if (strnlen_s(live, 144) != n || memcmp(live, src, n))
                continue;
            if (slot != 100)
                return 0;
            slot = i;
        }
    }
    if (slot >= 100)
        return 0;
    auto &item = frame->entries[slot];
    hits[slot] = Hit{};
    if (item.raw.size() != n || memcmp(src, item.raw.data(), n))
        return 0;
    const UINT pages[] = {1251, 1252, 949, 65001, 1250};
    bool passthrough =
        item.original == item.display &&
        (pages[frame->page] == GetACP() ||
         std::all_of(item.raw.begin(), item.raw.end(), [](unsigned char c) { return c < 128; }));
    LONG width = 0;
    int result = paint(chat, item, rect, color, width, passthrough);
    if (result && item.original != item.display) {
        chat_event(4);
        if (expectRecovery) {
            chat_event(64);
            expectRecovery = false;
        }
    }
    if (width > 0) {
        auto h = std::clamp(field<LONG>(chat, height), 8L, 90L);
        hits[slot] = {{rect.left, rect.top, rect.left + width, rect.top + h + 1}, slot};
    }
    return result;
}
extern "C" int __fastcall st_entry(void *chat, void *, const char *src, RECT rect, unsigned color) {
    if (int result = tryEntry(chat, src, rect, color))
        return result;
    return originalEntry(chat, src, rect, color);
}
namespace {
std::atomic<bool> menuRequested{};
void __cdecl openMenu(const char *) { menuRequested = true; }
void registerMenu() {
    auto input = field<void *>(base, api.input);
    static void *registered = nullptr;
    if (!input || registered == input)
        return;
    auto findCommand = reinterpret_cast<void *(__thiscall *)(void *, const char *)>(base + api.findCommand);
    using Add = void(__thiscall *)(void *, const char *, void(__cdecl *)(const char *));
    if (field<unsigned>(input, 0x14dc) < 144 && !findCommand(input, "translate"))
        reinterpret_cast<Add>(base + api.addCommand)(input, "translate", openMenu);
    registered = input;
}
} // namespace
extern "C" void translator_frame(unsigned, unsigned);
static bool needSize = true;
static std::atomic<bool> displayChanged{};
static unsigned refreshPasses = 0;
std::atomic<bool> refreshCursor{};
static int __cdecl finishChat(void *chat, int busy) {
    auto f = current();
    if (!f)
        return 0;
    auto dev = field<IDirect3DDevice9 *>(chat, device);
    if (!dev)
        return 0;
    D3DDEVICE_CREATION_PARAMETERS cp{};
    if (FAILED(dev->GetCreationParameters(&cp)))
        return 0;
    bindChatKeys(cp.hFocusWindow);
    if (displayChanged.exchange(false)) {
        needSize = true;
        refreshPasses = 3;
        if (lastChat) {
            chat_event(32);
            expectRecovery = true;
        }
    }
    const bool redrawAfterReset = refreshPasses != 0 && dev->TestCooperativeLevel() == D3D_OK;
    if (redrawAfterReset)
        --refreshPasses;
    if (lastChat != chat || lastVersion != f->version || redrawAfterReset) {
        lastVersion = f->version;
        lastChat = chat;
        hits.fill(Hit{});
        // Ask SA-MP to regenerate its cached chat surface on the next frame.
        int dirty = 1;
        std::memcpy(static_cast<unsigned char *>(chat) + redraw, &dirty, sizeof(dirty));
    }

    if (needSize) {
        IDirect3DSurface9 *buffer = nullptr;
        if (SUCCEEDED(dev->GetBackBuffer(0, 0, D3DBACKBUFFER_TYPE_MONO, &buffer))) {
            D3DSURFACE_DESC info{};
            if (SUCCEEDED(buffer->GetDesc(&info))) {
                translator_frame(info.Width, info.Height);
                needSize = false;
            }
            buffer->Release();
        }
    }
    registerMenu();
    bool focused = GetForegroundWindow() == cp.hFocusWindow;
    auto g = game();
    int mode = cursor(g);
    bool pressed = focused && (GetAsyncKeyState(VK_CONTROL) & 0x8000) &&
                   (GetAsyncKeyState(VK_MENU) & 0x8000) && (GetAsyncKeyState('T') & 0x8000);
    bool toggle = (pressed && !down && !busy) || menuRequested.exchange(false);
    down = pressed;
    if (ownsCursor && (g != cursorOwner || mode != 2)) {
        ownsCursor = false;
    }
    const Hit *hit = nullptr;
    if ((f->flags & 32) && !busy && focused && field<int>(chat, 8) != 0 && (mode == 2 || mode == 3) &&
        !(GetAsyncKeyState(VK_RBUTTON) & 0x8000)) {
        POINT p{};
        GetCursorPos(&p);
        ScreenToClient(cp.hFocusWindow, &p);
        auto bar = field<void *>(chat, 278 + 8);
        int start = bar ? field<int>(bar, 142) : 0;
        int count = std::clamp(field<int>(chat, 0), 0, 100);
        if (start >= 0 && start < 100) {
            for (int i = start; i < std::min(100, start + count); i++) {
                if (hits[i].slot != unsigned(i) || !PtInRect(&hits[i].rect, p))
                    continue;
                auto &item = f->entries[i];
                auto raw = static_cast<const char *>(chat) + entries + i * stride + 32;
                if (!item.raw.empty() && item.raw.size() == strnlen_s(raw, 144) &&
                    !memcmp(raw, item.raw.data(), item.raw.size()))
                    hit = &hits[i];
                break;
            }
        }
    }
    Hit anchor{};
    if (hit) {
        chat_event(8);
        anchor = *hit;
        for (auto &neighbor : hits) {
            if (neighbor.slot < 100 && abs(neighbor.rect.top - hit->rect.top) < 68)
                anchor.rect.right = std::max(anchor.rect.right, neighbor.rect.right);
        }
        hit = &anchor;
    }
    updateDraft(*f, focused && !toggle);
    bool open = renderUi(dev, *f, hit, toggle);
    if (focused && g && refreshCursor.exchange(false) && open && ownsCursor && mode == 2) {
        setCursor(g, 0);
        setCursor(g, 2);
    }
    if (open && focused && g && !mode && !ownsCursor) {
        setCursor(g, 2);
        ownsCursor = true;
        cursorOwner = g;
    }
    if ((!open || !focused) && ownsCursor) {
        if (g && g == cursorOwner && cursor(g) == 2)
            setCursor(g, 0);
        ownsCursor = false;
    }

    return open;
}
namespace {
void beforeChat();
void releaseFonts();
} // namespace
extern "C" void __fastcall st_draw(void *chat, void *) {
    beforeChat();
    originalDraw(chat);
    finishChat(chat, 0);
}
// Another plugin may own the entry callback. Observe only the chat sprite on
// the two client font instances, including cached draws before the world pass.
namespace {
using Narrow = int(WINAPI *)(void *, void *, const char *, int, RECT *, DWORD, DWORD);
struct FontScope {
    void ***object = nullptr;
    void **saved = nullptr;
    void *table[18]{};
    Narrow draw = nullptr;
    void attach(void *font, Narrow fn) {
        object = static_cast<void ***>(font);
        saved = *object;
        memcpy(table, saved, sizeof table);
        draw = reinterpret_cast<Narrow>(saved[14]);
        table[14] = reinterpret_cast<void *>(fn);
        *object = table;
    }
    void restore() {
        if (object && *object == table)
            *object = saved;
        object = nullptr;
    }
};
FontScope mainFont, shadeFont;
void *observed = nullptr;
struct Shadow {
    RECT rect;
    DWORD color;
    int len;
    char text[512];
};
Shadow outlines[8]{};
unsigned countShadows = 0;
void replay(void *batch) {
    for (unsigned i = 0; i < countShadows; i++) {
        auto &v = outlines[i];
        shadeFont.draw(shadeFont.object, batch, v.text, v.len, &v.rect, 288, v.color);
    }
    countShadows = 0;
}
int WINAPI observeShadow(void *self, void *batch, const char *text, int n, RECT *rect, DWORD flags,
                         DWORD color) {
    if (text && n == -1 && flags == 288 && batch == field<void *>(observed, sprite))
        if (auto len = strnlen_s(text, 512); len < 512)
            n = int(len);
    if (rect && text && flags == 288 && n >= 0 && n < 512 && countShadows < 8 &&
        batch == field<void *>(observed, sprite)) {
        auto &v = outlines[countShadows++];
        v.rect = *rect;
        v.color = color;
        v.len = n;
        memcpy(v.text, text, n);
        v.text[n] = 0;
        return 1;
    }
    return shadeFont.draw(self, batch, text, n, rect, flags, color);
}
int WINAPI observeText(void *self, void *batch, const char *text, int n, RECT *rect, DWORD flags,
                       DWORD color) {
    if (text && rect && flags == 288 && batch == field<void *>(observed, sprite)) {
        chat_event(2);
        if (int result = tryEntry(observed, text, *rect, color, n)) {
            countShadows = 0;
            return result;
        }
        replay(batch);
    }
    return mainFont.draw(self, batch, text, n, rect, flags, color);
}
void releaseFonts() {
    mainFont.restore();
    shadeFont.restore();
    observed = nullptr;
    countShadows = 0;
}
void observeFonts(void *chat) {
    if (!chat)
        return;
    auto fm = field<void *>(chat, fonts);
    if (!fm)
        return;
    auto font = field<void *>(fm, 0), shadow = field<void *>(fm, 8);
    if (!font || !shadow || font == shadow)
        return;
    if (observed == chat && mainFont.object == font && shadeFont.object == shadow &&
        *mainFont.object == mainFont.table && *shadeFont.object == shadeFont.table)
        return;
    if (observed) {
        // A reset may replace a font without notifying the old wrapper. Only
        // access the live objects still owned by this font manager.
        if (mainFont.object != font)
            mainFont.object = nullptr;
        if (shadeFont.object != shadow)
            shadeFont.object = nullptr;
        releaseFonts();
    }
    displayChanged.store(true);
    observed = chat;
    chat_event(1);
    mainFont.attach(font, observeText);
    shadeFont.attach(shadow, observeShadow);
}
void beforeChat() {
    if (!originalEntry && field<void *>(base, api.input))
        observeFonts(field<void *>(base, api.chat));
}
} // namespace
void restoreMenuCursor() {
    refreshCursor = true;
    displayChanged.store(true);
}
void afterChat() {
    if (originalDraw)
        return;
    beforeChat();
    if (auto chat = field<void *>(base, api.chat))
        finishChat(chat, 0);
}
extern "C" void __fastcall st_lost(void *self, void *) {
    releaseFonts();
    chat_event(16);
    expectRecovery = true;
    lastChat = nullptr;
    hits.fill(Hit{});
    restoreMenuCursor();
    needSize = true;
    lostUi();
    originalLost(self);
}

// Only translate a small font call while the corresponding native draw routine is active.
// SA-MP still decides visibility, lifetime, position and input handling.
using Little = void(__thiscall *)(void *, void *, const char *, RECT, int, unsigned, int);
namespace {
Draw labels = nullptr, bubbles = nullptr, dialog = nullptr;
Little little = nullptr;
thread_local int surface = 0;
struct Scope {
    int previous;
    Scope(int kind) : previous(surface) { surface = kind; }
    ~Scope() { surface = previous; }
};
} // namespace
extern "C" unsigned surface_text(unsigned page, int kind, const char *text, unsigned length, char *result,
                                 unsigned capacity);
extern "C" void st_surfaces(Draw a, Draw b, Draw c, Little draw) {
    labels = a;
    bubbles = b;
    dialog = c;
    little = draw;
}
static void __fastcall drawLabels(void *self, void *) {
    Scope guard(8);
    labels(self);
    beforeChat();
}
static void __fastcall drawBubbles(void *self, void *) {
    Scope guard(4);
    bubbles(self);
    beforeChat();
}
static void __fastcall drawDialog(void *self, void *) {
    Scope guard(field<int>(self, 44) == 3 ? 0 : 2);
    dialog(self);
}
// ID3DXFont::DrawTextW on the client's small font. Measure all runs before
// drawing so a failed layout can still use the unchanged native call.
static bool wideLittle(void *self, void *sprite, const char *utf8, int bytes, RECT bounds, int format,
                       unsigned color, int shadow) {
    auto wrapper = field<void *>(self, 4);
    auto font = wrapper ? field<void *>(wrapper, 4) : nullptr;
    auto outline = field<void *>(self, 12);
    if (!font || !outline || (format & DT_CALCRECT))
        return false;
    if (!sprite)
        sprite = field<void *>(self, 20);
    std::wstring str(bytes, L'\0');
    int size = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, utf8, bytes, str.data(), bytes);
    if (size <= 0)
        return false;
    str.resize(size);
    struct Piece {
        int x, y, begin, len;
        size_t column;
        unsigned ink;
    };
    std::vector<Piece> pieces;
    std::vector<int> lines(1, 0);
    std::vector<int> widths(1, 0);
    size_t column = 0;
    int cell = 0;
    int h = 0;
    unsigned ink = color;
    for (int i = 0; i < size;) {
        if (str[i] == L'\n') {
            lines.push_back(0);
            column = 0;
            cell = 0;
            ++i;
            continue;
        }
        if (str[i] == L'\r') {
            ++i;
            continue;
        }
        if (str[i] == L'\t') {
            ++column;
            if (column >= widths.size())
                widths.push_back(0);
            cell = 0;
            ++i;
            continue;
        }
        if (str[i] == L'{' && i + 7 < size && str[i + 7] == L'}' &&
            std::all_of(str.begin() + i + 1, str.begin() + i + 7,
                        [](wchar_t c) { return iswxdigit(c) != 0; })) {
            ink = (color & 0xff000000u) | unsigned(wcstoul(str.c_str() + i + 1, nullptr, 16));
            i += 8;
            continue;
        }
        int begin = i++;
        while (i < size && str[i] != L'{' && str[i] != L'\t' && str[i] != L'\n' && str[i] != L'\r')
            ++i;
        RECT r{}, extra{};
        auto probe = str.substr(begin, i - begin) + L"M";
        if (!wide(font)(font, nullptr, probe.data(), int(probe.size()), &r, DT_CALCRECT | DT_SINGLELINE,
                        ink) ||
            !wide(font)(font, nullptr, L"M", 1, &extra, DT_CALCRECT | DT_SINGLELINE, ink))
            return false;
        pieces.push_back({cell, int(lines.size() - 1), begin, i - begin, column, ink});
        cell += r.right - extra.right;
        widths[column] = std::max(widths[column], cell);
        lines.back() = cell;
        h = std::max(h, int(r.bottom));
    }
    if (pieces.empty() || h <= 0)
        return false;
    if (widths.size() > 1) {
        // Empty cells consume a gap too. Header and body share the measured stops.
        int total = 0;
        for (auto &width : widths) {
            int next = total + width + std::max(h, 8);
            width = total;
            total = next;
        }
        for (auto &piece : pieces)
            piece.x += widths[piece.column];
        std::fill(lines.begin(), lines.end(), total - std::max(h, 8));
    }
    int top = bounds.top;
    int space = bounds.bottom - top - h * int(lines.size());
    if (format & DT_VCENTER)
        top += space / 2;
    else if (format & DT_BOTTOM)
        top += space;
    for (auto &p : pieces) {
        int left = bounds.left + p.x;
        int pad = bounds.right - bounds.left - lines[p.y];
        if (format & DT_CENTER)
            left += pad / 2;
        else if (format & DT_RIGHT)
            left += pad;
        RECT r{left, top + h * p.y, bounds.right, bounds.bottom};
        if (shadow) {
            for (auto delta : std::array<POINT, 4>{{{1, 0}, {-1, 0}, {0, 1}, {0, -1}}}) {
                RECT q = r;
                OffsetRect(&q, delta.x, delta.y);
                wide(outline)(outline, sprite, str.data() + p.begin, p.len, &q, DT_NOCLIP | DT_SINGLELINE,
                              color & 0xff000000u);
            }
        }
        wide(font)(font, sprite, str.data() + p.begin, p.len, &r, DT_NOCLIP | DT_SINGLELINE, p.ink);
    }
    return true;
}
static void __fastcall drawLittle(void *self, void *, void *sprite, const char *text, RECT rect, int format,
                                  unsigned color, int shadow) {
    if (surface && text && *text) {
        size_t length = strnlen_s(text, 4097);
        if (length && length <= 4096) {
            char output[8192];
            auto frame = current();
            unsigned n =
                frame ? surface_text(frame->page, surface, text, unsigned(length), output, sizeof(output))
                      : 0;
            if (n & 0x80000000u) {
                if (wideLittle(self, sprite, output, int(n & 0x7fffffffu), rect, format, color, shadow))
                    return;
            } else if (n) {
                little(self, sprite, output, rect, format, color, shadow);
                return;
            }
        }
    }
    little(self, sprite, text, rect, format, color, shadow);
}
extern "C" void *st_callback(unsigned i) {
    if (i >= 7)
        return inputCallback(i);
    if (i == 3)
        return reinterpret_cast<void *>(&drawLabels);
    if (i == 4)
        return reinterpret_cast<void *>(&drawBubbles);
    if (i == 5)
        return reinterpret_cast<void *>(&drawDialog);
    if (i == 6)
        return reinterpret_cast<void *>(&drawLittle);
    if (i == 0)
        return reinterpret_cast<void *>(&st_entry);
    if (i == 1)
        return reinterpret_cast<void *>(&st_draw);
    return reinterpret_cast<void *>(&st_lost);
}

// Exercise the same Unicode draw calls against a real D3DX9 font and sprite
// in the standalone, hidden test device. No game code is loaded by the test.
namespace {
int __fastcall captureStyle(void *chat, void *, const char *text, RECT rect, unsigned color) {
    auto mode = field<int>(chat, 8);
    return text && *text && rect.left == 41 && color == 0x80aabbcc && mode >= 1 && mode <= 2 ? mode : 0;
}
} // namespace
bool testChatFont(IDirect3DDevice9 *d, const Frame &f) {
    if (!testDraft())
        return false;
    auto dx = LoadLibraryExW(L"d3dx9_25.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!dx)
        return false;
    using MakeFont = HRESULT(WINAPI *)(IDirect3DDevice9 *, int, UINT, UINT, UINT, BOOL, DWORD, DWORD, DWORD,
                                       DWORD, LPCWSTR, void **);
    using MakeSprite = HRESULT(WINAPI *)(IDirect3DDevice9 *, void **);
    auto create = reinterpret_cast<MakeFont>(GetProcAddress(dx, "D3DXCreateFontW"));
    auto spriteFactory = reinterpret_cast<MakeSprite>(GetProcAddress(dx, "D3DXCreateSprite"));
    void *font = nullptr, *batch = nullptr;
    bool ok = false;
    if (create && spriteFactory && SUCCEEDED(create(d, -17, 0, 600, 1, 0, 1, 0, 4, 0, L"Arial", &font)) &&
        SUCCEEDED(spriteFactory(d, &batch))) {
        void *wrapper[] = {*static_cast<void ***>(font), font};
        void *fm[] = {wrapper, wrapper, font, font, nullptr, batch};
        std::array<unsigned char, 25600> sample{};
        auto fmPtr = fm;
        int mode = 2;
        memcpy(sample.data() + fonts, &fmPtr, 4);
        memcpy(sample.data() + sprite, &batch, 4);
        memcpy(sample.data() + 8, &mode, 4);
        auto table = *static_cast<void ***>(batch);
        auto begin = reinterpret_cast<HRESULT(WINAPI *)(void *, DWORD)>(table[8]);
        auto end = reinterpret_cast<HRESULT(WINAPI *)(void *)>(table[11]);
        if (SUCCEEDED(begin(batch, 16))) {
            const char *wideSample = "한글\t\t{FF0000}текст\n표\t42\tABC";
            ok = wideLittle(fm, batch, wideSample, int(strlen(wideSample)), {5, 120, 420, 190}, 0, 0xffffffff,
                            1);
            observeFonts(sample.data());
            if (!displayChanged.exchange(false))
                ok = false;
            observeFonts(sample.data());
            if (displayChanged.load())
                ok = false;
            int y = 26;
            for (const auto &item : f.entries) {
                if (item.raw.empty())
                    continue;
                const unsigned slot = unsigned(&item - f.entries.data());
                if (item.raw.size() >= 144)
                    return false;
                char *raw = reinterpret_cast<char *>(sample.data() + entries + slot * stride + 32);
                memcpy(raw, item.raw.c_str(), item.raw.size() + 1);
                const LONG left = base ? 26 : 41;
                RECT finalRect{left, y, 550, y + 23};
                auto cb = reinterpret_cast<Narrow>(static_cast<void **>(wrapper[0])[14]);
                observeShadow(font, batch, raw, int(item.raw.size()), &finalRect, 288, 0xff000000);
                if (!cb(wrapper, batch, raw, int(item.raw.size()), &finalRect, 288, 0xffffffff) ||
                    countShadows || hits[slot].rect.left != left || hits[slot].rect.right <= left ||
                    memcmp(raw, item.raw.c_str(), item.raw.size() + 1))
                    ok = false;
                // Native rendering must receive the exact color including alpha and the original F7 mode.
                if (!item.native.empty() && !base) {
                    originalEntry = reinterpret_cast<Entry>(captureStyle);
                    for (int state : {1, 2}) {
                        memcpy(sample.data() + 8, &state, 4);
                        if (tryEntry(sample.data(), raw, finalRect, 0x80aabbcc) != state)
                            ok = false;
                    }
                    originalEntry = nullptr;
                }
                // A different renderer may reposition a line and pass a bounded copy.
                if (!base) {
                    auto copy = item.raw;
                    RECT moved = finalRect;
                    OffsetRect(&moved, 27, 13);
                    if (!tryEntry(sample.data(), copy.data(), moved, 0xffffffff, int(copy.size())) ||
                        hits[slot].rect.left != moved.left || hits[slot].rect.top != moved.top)
                        ok = false;
                    if (tryEntry(sample.data(), copy.data(), moved, 0xffffffff, int(copy.size()) - 1))
                        ok = false;
                }
                // A stale row must fall through to the previous renderer.
                *raw = 0;
                if (tryEntry(sample.data(), raw, {left, y, 550, y + 23}, 0xffffffff))
                    ok = false;
                y += 23;
            }
            releaseFonts();
            if (wrapper[0] != *static_cast<void ***>(font))
                ok = false;
            if (FAILED(end(batch)))
                ok = false;
        }
    }
    if (batch)
        static_cast<IUnknown *>(batch)->Release();
    if (font)
        static_cast<IUnknown *>(font)->Release();
    FreeLibrary(dx);
    return ok;
}

extern "C" void st_profile(const size_t *methods, const size_t *globals) {
    std::memcpy(&api, methods, 18 * sizeof(size_t));
    std::memcpy(&api.chat, globals, 4 * sizeof(size_t));
}
