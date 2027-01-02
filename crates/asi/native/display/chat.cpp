#include "../client.h"
#include "../menu/ui.h"
#include "../editor/input.h"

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
DrawTextWide nativeWide(void *font) {
    // ID3DXFont::DrawTextW, paired with the DrawTextA slot used by the stock chat.
    return (*static_cast<DrawTextWide **>(font))[15];
}
} // namespace
#include "unicode.inl"
namespace {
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
    // A color change can occur inside an RTL phrase or a grapheme. Keep
    // the field's context intact when the stock font needs help.
    if (!measureOnly && !item.colored.empty()) {
        const auto *s = item.colored.data();
        const int n = int(item.colored.size());
        const bool outline = field<int>(chat, 8) == 2;
        const DWORD ink = alpha | (item.parts.front().color & 0x00ffffffu);
        RECT body{}, drop{};
        if (bundledWide(font, batch, s, n, &body, flags | DT_CALCRECT, ink) &&
            (!outline || bundledWide(shadow, batch, s, n, &drop, flags | DT_CALCRECT, alpha, true))) {
            width = body.right - body.left;
            rect.right = std::max(rect.right, rect.left + width + 1);
            if (outline) {
                for (int radius = 1; radius <= (large ? 2 : 1); ++radius)
                    for (auto delta : std::array<POINT, 4>{{{0,-1},{0,1},{-1,0},{1,0}}}) {
                        RECT q = rect;
                        OffsetRect(&q, radius * delta.x, radius * delta.y);
                        bundledWide(shadow, batch, s, n, &q, flags, alpha, true);
                    }
            }
            return bundledWide(font, batch, s, n, &rect, flags, ink);
        }
    }
    int result = 0;
    LONG x = rect.left;
    for (const auto &part : item.parts) {
        const auto *s = part.text.c_str();
        int n = int(part.text.size());
        RECT box{};
        if (!measureWide(font, s, n, box, color)) return result;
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
// Only called from the chat sprite's font callback. A replacement may
// supply a complete bounded row without ever populating CChat::entries.
static unsigned replacementSlot(const Frame &frame, const char *src, size_t n) {
    unsigned slot = 100;
    for (unsigned i = 0; i < frame.entries.size(); ++i) {
        const auto &raw = frame.entries[i].raw;
        if (raw.empty() || raw.size() != n || memcmp(raw.data(), src, n))
            continue;
        if (slot != 100)
            return 100;
        slot = i;
    }
    return slot;
}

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
    if (frame->external) {
        if (offset < stride * 100 || originalEntry)
            return 0;
        slot = replacementSlot(*frame, src, n);
        if (slot < 100) {
            chat_event(1u << 25);
            if (frame->entries[slot].display == frame->entries[slot].original)
                return 0;
        }
    } else if (offset < stride * 100) {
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
    bool passthrough =
        item.original == item.display &&
        (frame->codePage == GetACP() ||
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
    if (!input || registered == input || !api.findCommand || !api.addCommand)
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
    struct ClearHover {
        ~ClearHover() { roomHover = {}; }
    } clearHover;
    auto f = current();
    if (!f)
        return 0;
    auto dev = field<IDirect3DDevice9 *>(chat, device);
    if (!dev)
        return 0;
    D3DDEVICE_CREATION_PARAMETERS cp{};
    if (FAILED(dev->GetCreationParameters(&cp)))
        return 0;
    room_frame();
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
    // A verified cache becomes visible once, including for old history
    // rendered to a texture before the worker completed.
    static bool fontsReady = false;
    const bool ready = sur::sur_ready();
    if (lastChat != chat || lastVersion != f->version || redrawAfterReset || fontsReady != ready) {
        fontsReady = ready;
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
    POINT p{};
    RECT client{};
    const auto now = GetTickCount64();
    const bool pointer = (f->flags & 32) && !busy && focused &&
        !(GetAsyncKeyState(VK_RBUTTON) & 0x8000) && GetCursorPos(&p) &&
        ScreenToClient(cp.hFocusWindow, &p) && GetClientRect(cp.hFocusWindow, &client) &&
        PtInRect(&client, p);
    const bool nativeCursor = mode == 2 || mode == 3;
    if (!roomHover.item.original.empty()) {
        CURSORINFO info{sizeof(CURSORINFO)};
        const bool visible = nativeCursor || (GetCursorInfo(&info) && (info.flags & CURSOR_SHOWING));
        if (!hoverAllowed(pointer, visible, p, roomHover.bounds, now))
            roomHover = {};
    }
    if (pointer && nativeCursor && field<int>(chat, 8) != 0 && now >= hoverAfter.load()) {
        auto bar = field<void *>(chat, 278 + 8);
        int start = bar ? field<int>(bar, 142) : 0;
        int count = std::clamp(field<int>(chat, 0), 0, 100);
        if (f->external) {
            start = 0;
            count = 100;
        }
        if (start >= 0 && start < 100) {
            for (int i = start; i < std::min(100, start + count); i++) {
                if (hits[i].slot != unsigned(i) || !PtInRect(&hits[i].rect, p))
                    continue;
                auto &item = f->entries[i];
                auto raw = static_cast<const char *>(chat) + entries + i * stride + 32;
                if (f->external || (!item.raw.empty() && item.raw.size() == strnlen_s(raw, 144) &&
                                    !memcmp(raw, item.raw.data(), item.raw.size())))
                    hit = &hits[i];
                break;
            }
        }
    }
    if (hit)
        chat_event(8);
    updateDraft(*f, focused, toggle || settingsVisible.load());
    bool open = renderUi(dev, *f, hit, toggle);
    if (f->external)
        hits.fill(Hit{});
    if (focused && g && refreshCursor.exchange(false) && open && ownsCursor && mode == 2) {
        setCursor(g, 0);
        setCursor(g, 2);
    }
    if (open && focused && g && api.setCursor && !mode && !ownsCursor) {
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
void handOffMenuCursor(bool opening) {
    if (!ownsCursor)
        return;
    auto g = game();
    ownsCursor = false;
    // Let the client establish its own input mode. Closing settings must
    // not release the cursor a second time after the chat has opened.
    if (opening && g && g == cursorOwner && cursor(g) == 2 && api.setCursor)
        setCursor(g, 0);
}
void afterChat() {
    if (originalDraw)
        return;
    beforeChat();
    if (auto chat = field<void *>(base, api.chat))
        finishChat(chat, 0);
}
extern "C" void __fastcall st_lost(void *self, void *) {
    sur::sur_reset(nullptr);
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
thread_local void *activePanel = nullptr;
thread_local int surface = 0;
struct Scope {
    int previous;
    Scope(int kind) : previous(surface) { surface = kind; }
    ~Scope() { surface = previous; }
};
} // namespace
extern "C" unsigned surface_text(unsigned page, int kind, const char *text, unsigned length, char *result,
                                 unsigned capacity, unsigned base);
extern "C" void sample_labels(void *pool);
static bool samplePool = false;
extern "C" void st_surfaces(Draw a, Draw b, Draw c, Little draw, bool pool) {
    samplePool = pool;
    labels = a;
    bubbles = b;
    dialog = c;
    little = draw;
}
static void __fastcall drawLabels(void *self, void *) {
    Scope guard(8);
    if (samplePool)
        sample_labels(self);
    labels(self);
    beforeChat();
}
static void __fastcall drawBubbles(void *self, void *) {
    Scope guard(4);
    bubbles(self);
    beforeChat();
}
// ID3DXFont::DrawTextW on the client's small font. Measure all runs before
// drawing so a failed layout can still use the unchanged native call.
static int drawRuns(void *font, void *outline, void *sprite, const char *utf8, int bytes,
                    RECT bounds, int format, unsigned color, int shadow,
                    std::vector<int> *stops, bool panelRow, int *measure = nullptr) {
    std::wstring str(bytes, L'\0');
    int size = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, utf8, bytes, str.data(), bytes);
    if (size <= 0)
        return false;
    str.resize(size);
    struct Piece {
        int x, y, begin, len;
        size_t column;
        unsigned ink;
        bool joined = false;
    };
    std::vector<Piece> pieces;
    std::vector<int> lines(1, 0);
    std::vector<int> widths(1, 0);
    size_t column = 0;
    int cell = 0;
    int h = 0;
    unsigned ink = color;
    auto readColor = [&](int i, unsigned &value) {
        if (str[i] != L'{' || i + 7 >= size || str[i + 7] != L'}' ||
            !std::all_of(str.begin() + i + 1, str.begin() + i + 7,
                         [](wchar_t c) { return iswxdigit(c) != 0; }))
            return false;
        value = (color & 0xff000000u) | unsigned(wcstoul(str.c_str() + i + 1, nullptr, 16));
        return true;
    };
    for (int i = 0; i < size;) {
        if (str[i] == L'\n' || str[i] == L'\r') {
            if (str[i] == L'\r' && i + 1 < size && str[i + 1] == L'\n') ++i;
            lines.push_back(0);
            column = 0;
            cell = 0;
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
        // Keep the existing line and tab planner. Only the cell's shaped
        // text has to see all its color spans at once.
        if (i == 0 || str[i-1] == L'\t' || str[i-1] == L'\r' || str[i-1] == L'\n') {
            int end = i;
            unsigned lastInk = ink;
            bool colored = false;
            while (end < size && str[end] != L'\t' && str[end] != L'\n' && str[end] != L'\r') {
                if (readColor(end, lastInk)) {
                    colored = true;
                    end += 8;
                } else ++end;
            }
            RECT box{}, drop{};
            constexpr DWORD calc = DT_CALCRECT | DT_SINGLELINE;
            const auto *s = str.data() + i;
            if (colored && bundledWide(font, sprite, s, end-i, &box, calc, ink) &&
                (!shadow || bundledWide(outline, sprite, s, end-i, &drop, calc, color & 0xff000000u, true))) {
                pieces.push_back({cell, int(lines.size() - 1), i, end-i, column, ink, true});
                cell += box.right;
                widths[column] = std::max(widths[column], cell);
                lines.back() = cell;
                h = std::max(h, int(box.bottom));
                ink = lastInk;
                i = end;
                continue;
            }
        }
        if (readColor(i, ink)) {
            i += 8;
            continue;
        }
        int begin = i++;
        while (i < size && str[i] != L'{' && str[i] != L'\t' && str[i] != L'\n' && str[i] != L'\r')
            ++i;
        RECT r{};
        if (!measureWide(font, str.data()+begin, i-begin, r, ink)) return false;
        pieces.push_back({cell, int(lines.size() - 1), begin, i - begin, column, ink});
        cell += r.right;
        widths[column] = std::max(widths[column], cell);
        lines.back() = cell;
        h = std::max(h, int(r.bottom));
    }
    if (pieces.empty() || h <= 0)
        return false;
    if (panelRow && (lines.size() != 1 ||
                     widths.front() > bounds.right - bounds.left || h > bounds.bottom - bounds.top))
        return 0;
    if (widths.size() > 1) {
        // Empty cells consume a gap too. Header and body share the measured stops.
        int total = 0;
        for (auto &width : widths) {
            int next = total + width + std::max(h, 8);
            width = total;
            total = next;
        }
        // Fall through before drawing any pixels if the translated grid
        // would escape the bounds supplied by the owner.
        if (bounds.right > bounds.left && total - std::max(h, 8) > bounds.right - bounds.left)
            return false;
        // A zero-height guide or an explicit unclipped draw supplies only an
        // anchor. For a finite box, decline the whole grid before any row leaks.
        if (!(format & DT_NOCLIP) && bounds.bottom > bounds.top &&
            h * int(lines.size()) > bounds.bottom - bounds.top)
            return false;
        if (stops) *stops = widths;
        for (auto &piece : pieces)
            piece.x += widths[piece.column];
        std::fill(lines.begin(), lines.end(), total - std::max(h, 8));
    }
    if (measure) {
        *measure = *std::max_element(lines.begin(), lines.end());
        return h;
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
                if (p.joined)
                    bundledWide(outline, sprite, str.data() + p.begin, p.len, &q, DT_NOCLIP | DT_SINGLELINE,
                                color & 0xff000000u, true);
                else
                    wide(outline)(outline, sprite, str.data() + p.begin, p.len, &q, DT_NOCLIP | DT_SINGLELINE,
                                  color & 0xff000000u);
            }
        }
        if (!wide(font)(font, sprite, str.data() + p.begin, p.len, &r, DT_NOCLIP | DT_SINGLELINE, p.ink))
            return 0;
    }
    return h * int(lines.size());
}

static bool wideLittle(void *self, void *sprite, const char *utf8, int bytes, RECT bounds, int format,
                       unsigned color, int shadow, std::vector<int> *stops = nullptr) {
    auto wrapper = field<void *>(self, 4);
    auto font = wrapper ? field<void *>(wrapper, 4) : nullptr;
    auto outline = field<void *>(self, 12);
    if (!font || !outline || (format & DT_CALCRECT))
        return false;
    // Dialog prompts pass null. Mirror the native helper's Begin/End pair
    // only for the manager's own sprite. Callers own any supplied batch.
    auto draw = [&] {
        return drawRuns(font, outline, sprite, utf8, bytes, bounds, format, color, shadow, stops, false) > 0;
    };
    if (sprite)
        return draw();
    sprite = field<void *>(self, 20);
    if (!sprite)
        return draw(); // D3DXFont can manage its own sprite.
    auto table = *static_cast<void ***>(sprite);
    auto begin = reinterpret_cast<HRESULT(WINAPI *)(void *, DWORD)>(table[8]);
    auto end = reinterpret_cast<HRESULT(WINAPI *)(void *)>(table[11]);
    if (FAILED(begin(sprite, 0x10))) // D3DXSPRITE_ALPHABLEND
        return false;
    bool drawn = draw();
    return SUCCEEDED(end(sprite)) && drawn;
}
// Show measures the prompt once. Reuse its layout pass without reopening
// the dialog, resetting focus or inspecting the contents of the editor.
struct Prompt {
    const char *source = nullptr;
    void *manager = nullptr;
    char text[8192];
    unsigned size = 0;
};
static thread_local Prompt *activePrompt = nullptr;

static Draw promptLayout(unsigned char *module, const ClientApi &profile, void *&manager) {
    if (profile.dialogDraw < 0x390)
        return nullptr;
    auto draw = module + profile.dialogDraw;
    auto layout = draw - 0x390;
    // Verify the call from Show, the minimum button width calculation,
    // and the small font receiver at the actual prompt draw site.
    constexpr unsigned char start[] = {0x83,0xec,0x10,0x53,0x55,0x56,0x8b,0xf1,0x8b,0x46,0x14,
                                       0x8b,0x4e,0x0c,0x8d,0x44,0x00,0x1e};
    __try {
        if (memcmp(layout, start, sizeof start) || layout[0x1ab] != 0xc3 ||
            field<unsigned short>(draw, 0xbb) != 0x0d8b || draw[0xc3] != 0xe8 ||
            draw + 0xc8 + field<int>(draw, 0xc4) != module + profile.smallText)
            return nullptr;
        for (int offset : {0xdcf, 0xd6f}) {
            if (draw[offset] == 0xe8 && draw + offset + 5 + field<int>(draw, offset + 1) == layout) {
                manager = *field<void **>(draw, 0xbd);
                return reinterpret_cast<Draw>(layout);
            }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return nullptr;
    }
    return nullptr;
}

extern "C" bool st_check_prompt(unsigned char *module, size_t draw, size_t font) {
    ClientApi profile{};
    profile.dialogDraw = draw;
    profile.smallText = font;
    void *manager = nullptr;
    return promptLayout(module, profile, manager) != nullptr;
}

static int promptWidth(int original, int measured, int available) {
    return measured > 0 && measured <= available - 40 ? std::max(original, measured + 40) : original;
}

static void preparePrompt(void *owner, Prompt &p) {
    int style = field<int>(owner, 44);
    if (style != 0 && style != 1 && style != 3)
        return;
    auto body = field<const char *>(owner, 52);
    int width = field<int>(owner, 12), x = field<int>(owner, 4);
    int button = field<int>(owner, 20), sourceWidth = field<int>(owner, 56);
    if (!body || !field<void *>(owner, 36) || width != field<int>(activePanel, 0x11e) ||
        x != field<int>(activePanel, 0x116) || x < 0 || x > 32768 || width > 32768 ||
        button <= 0 || button > 8192 || sourceWidth < 0 || sourceWidth > 32768)
        return;
    int original = std::max(sourceWidth + 40, button * 2 + 30);
    struct Resize {
        void *panel;
        const char *body;
        int id, original, applied;
    };
    static thread_local Resize last{};
    int id = field<int>(owner, 48);
    if (!little || (width != original &&
        (last.panel != activePanel || last.body != body || last.id != id ||
         last.original != original || last.applied != width)))
        return;
    auto layout = promptLayout(base, api, p.manager);
    if (!layout || !p.manager || width < original)
        return;
    auto frame = current();
    size_t len = strnlen_s(body, 4097);
    if (!frame || !len || len > 4096)
        return;
    int measured = 0;
    unsigned n = surface_text(frame->page, 0x402, body, unsigned(len), p.text, sizeof p.text, 0xffa9c4e4);
    auto wrapper = field<void *>(p.manager, 4);
    auto font = wrapper ? field<void *>(wrapper, 4) : nullptr;
    if (n && font && field<void *>(p.manager, 12) &&
        drawRuns(font, nullptr, nullptr, p.text, n, {}, 0, 0, 0, nullptr, false, &measured) &&
        measured <= width + 2 * x - 40)
        p.size = n;
    p.source = body;
    int target = promptWidth(original, measured, width + 2 * x);
    if (target != width) {
        memcpy(static_cast<unsigned char *>(owner) + 12, &target, sizeof target);
        layout(owner);
        last = {activePanel, body, id, original, target};
    }
}

extern "C" void dialog_drawing(bool drawing);
extern "C" void dialog_list(unsigned page, int id, int style, const char *body, unsigned len);

// Only prefetch the server-owned list when the native control is live.
// Replacement panels and edit buffers never supply document contents.
static void observeList(void *owner, unsigned page) {
    __try {
        int style = field<int>(owner, 44);
        if (style == 0 || style == 1 || style == 3) {
            // Only static server text. Never inspect password dialogs or editor buffers.
            auto body = style != 3 ? field<const char *>(owner, 52) : nullptr;
            size_t length = body ? strnlen_s(body, 4097) : 0;
            dialog_list(page, field<int>(owner, 48), style, body, length <= 4096 ? unsigned(length) : 0);
            return;
        }
        if (style != 2 && style != 4 && style != 5)
            return;
        auto list = field<void *>(owner, 32);
        if (!list || field<void *>(list, 0x18) != activePanel || field<int>(list, 0x30) != 8 ||
            !field<unsigned char>(list, 4) || !field<void *>(list, 0x14c) || field<int>(list, 0x150) <= 0)
            return;
        auto body = field<const char *>(owner, 52);
        if (!body)
            return;
        size_t length = strnlen_s(body, 4097);
        if (length && length <= 4096)
            dialog_list(page, field<int>(owner, 48), style, body, unsigned(length));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        // An unavailable snapshot leaves the independently verified draws intact.
    }
}

static void __fastcall drawDialog(void *self, void *) {
    // The small font draws the server prompt even in password dialogs.
    Scope guard(2);
    auto previous = activePanel;
    activePanel = base && field<void *>(base, api.dialog) == self && field<int>(self, 40)
                      ? field<void *>(self, 28) : nullptr;
    Prompt prompt;
    auto saved = activePrompt;
    if (activePanel) {
        dialog_drawing(true);
        if (auto frame = current())
            observeList(self, frame->page);
        preparePrompt(self, prompt);
    }
    activePrompt = &prompt;
    dialog(self);
    if (activePanel)
        dialog_drawing(false);
    activePrompt = saved;
    activePanel = previous;
}
#include "dxut.inl"
#include "gta.inl"

static void __fastcall drawLittle(void *self, void *, void *sprite, const char *text, RECT rect, int format,
                                  unsigned color, int shadow) {
    if (surface == 2 && activePrompt && activePrompt->source == text && activePrompt->manager == self) {
        if (!activePrompt->size || !wideLittle(self, sprite, activePrompt->text, activePrompt->size,
                                               rect, format, color, shadow))
            little(self, sprite, text, rect, format, color, shadow);
        return;
    }
    if (surface && text && *text) {
        size_t length = strnlen_s(text, 4097);
        if (length && length <= 4096) {
            char output[8192];
            auto frame = current();
            unsigned n =
                frame ? surface_text(frame->page, surface, text, unsigned(length), output, sizeof(output), color)
                      : 0;
            if (n & 0x80000000u) {
                if (wideLittle(self, sprite, output, int(n & 0x7fffffffu), rect, format, color, shadow)) {
                    return;
                }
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

// Deterministic coordinates for the hidden DX9 fixture. The real D3DX font
// checks below exercise the same renderer with device-dependent metrics.
struct TableProbe {
    struct Cell {
        std::wstring text;
        LONG x, y;
        DWORD ink;
    };
    DrawTextWide *methods;
    std::vector<Cell> drawn;
    const char *original = nullptr;
    int calls = 0;
    static int WINAPI draw(void *self, void *, const wchar_t *text, int len, RECT *r, DWORD flags, DWORD ink) {
        if (flags & DT_CALCRECT) {
            r->right = r->left + len * 8;
            r->bottom = r->top + 14;
        } else {
            auto probe = static_cast<TableProbe *>(self);
            probe->drawn.push_back({std::wstring(text, len), r->left, r->top, ink});
        }
        return 14;
    }
    static void __fastcall native(void *self, void *, void *, const char *text, RECT, int, unsigned, int) {
        auto probe = static_cast<TableProbe *>(self);
        probe->original = text;
        ++probe->calls;
    }
};

struct PromptBatch {
    void **methods;
    bool open = false;
    int submitted = 0;
    static HRESULT WINAPI begin(PromptBatch *self, DWORD flags) {
        if (self->open || flags != 0x10)
            return E_FAIL;
        self->open = true;
        return S_OK;
    }
    static HRESULT WINAPI end(PromptBatch *self) {
        if (!self->open)
            return E_FAIL;
        self->open = false;
        ++self->submitted;
        return S_OK;
    }
};

static bool testTableLayout() {
    DrawTextWide methods[16]{};
    methods[15] = TableProbe::draw;
    TableProbe probe{methods};
    void *wrapper[] = {nullptr, &probe};
    void *fm[] = {nullptr, wrapper, nullptr, &probe, nullptr, nullptr};
    const unsigned baseInk = 0x80543210;
    const RECT bounds{10, 20, 498, 100};
    // A dialog supplies no batch. Submit the prompt, close even on a
    // rejected layout, and leave an externally opened batch untouched.
    void *slots[12]{};
    slots[8] = reinterpret_cast<void *>(PromptBatch::begin);
    slots[11] = reinterpret_cast<void *>(PromptBatch::end);
    PromptBatch batch{slots};
    fm[5] = &batch;
    if (!wideLittle(fm, nullptr, "Login", 5, bounds, 0x140, baseInk, 1) ||
        batch.open || batch.submitted != 1 || probe.drawn.size() != 5 ||
        probe.drawn.back().text != L"Login" ||
        wideLittle(fm, nullptr, "A\tB", 3, {0, 0, 1, 1}, 0, baseInk, 0) ||
        batch.open || batch.submitted != 2)
        return false;
    batch.open = true;
    if (!wideLittle(fm, &batch, "A", 1, bounds, 0, baseInk, 0) ||
        !batch.open || batch.submitted != 2)
        return false;
    fm[5] = nullptr;
    probe.drawn.clear();
    // With no active translation surface, forward the exact native buffer once.
    const char original[] = "\xD2\xEE\xE2\xE0\xF0\t\t99$";
    {
        Scope disabled(0);
        auto saved = little;
        little = reinterpret_cast<Little>(TableProbe::native);
        drawLittle(&probe, nullptr, nullptr, original, bounds, DT_CENTER, baseInk, 0);
        little = saved;
    }
    if (probe.calls != 1 || probe.original != original || !probe.drawn.empty())
        return false;
    // A colored DXUT cell fits exactly. A shorter box must keep the entire native row.
    const char tagged[] = "A{FF0000}한B";
    auto cell = [&](int width, int height) {
        return paintRow(&probe, nullptr, tagged, sizeof(tagged) - 1, {0, 0, width, height},
                        DT_SINGLELINE, baseInk);
    };
    if (cell(23, 14) || cell(24, 13) || !probe.drawn.empty() || cell(24, 14) != 14 ||
        probe.drawn.size() != 2 || probe.drawn[0].ink != baseInk || probe.drawn[1].ink != 0x80ff0000 ||
        probe.drawn[1].x != 8 || probe.drawn[1].text != L"한B")
        return false;
    // The full LIST row must fit, including a blank cell and the command.
    probe.drawn.clear();
    const char tabbed[] = "{FF9900}A\t\t{00FF00}B";
    auto inlineRow = [&](int width, int height) {
        return paintRow(&probe, nullptr, tabbed, sizeof(tabbed) - 1, {0, 0, width, height},
                        DT_EXPANDTABS | DT_NOCLIP, baseInk, true);
    };
    if (inlineRow(43, 14) || inlineRow(44, 13) || !probe.drawn.empty() ||
        inlineRow(44, 14) != 14 || probe.drawn.size() != 2 ||
        probe.drawn[0].x != 0 || probe.drawn[1].x != 36 ||
        probe.drawn[0].ink != 0x80ff9900 || probe.drawn[1].ink != 0x8000ff00)
        return false;
    // Unicode original and translated presentations. A missing middle cell
    // must not move the price, even when the translation widens column zero.
    for (auto sample : {"Товар\tОписание\tЦена\r\n{FF0000}Чай\t\t99$\r\nA\t{00AAFF}B\t",
                        "Item\tDescription\tPrice\r\n{FF0000}Hot green tea\t\t99$\r\nA\t{00AAFF}B\t",
                        "항목\t설명\t가격\r\n{FF0000}녹차\t\t99$\r\nA\t{00AAFF}B\t"}) {
        auto draw = [&](RECT rect, int flags) {
            probe.drawn.clear();
            return wideLittle(fm, nullptr, sample, int(strlen(sample)), rect, flags, baseInk, 0);
        };
        for (int align : {0, int(DT_RIGHT), int(DT_CENTER)}) {
            for (int vertical : {0, int(DT_BOTTOM), int(DT_VCENTER)}) {
                if (!draw(bounds, align | vertical) || probe.drawn.size() != 7)
                    return false;
                const auto &c = probe.drawn;
                auto width = [&](int i) { return int(c[i].text.size()) * 8; };
                int second = std::max(width(0), width(3)) + 14;
                int third = second + std::max(width(1), width(6)) + 14;
                int pad = bounds.right - bounds.left - third - std::max(width(2), width(4));
                int left = bounds.left + (align == DT_RIGHT ? pad : align == DT_CENTER ? pad / 2 : 0);
                int top = bounds.top + (vertical == DT_BOTTOM ? 38 : vertical == DT_VCENTER ? 19 : 0);
                if (c[0].x != left || c[3].x != left || c[5].x != left || c[1].x != left + second ||
                    c[6].x != c[1].x || c[2].x != left + third || c[4].x != c[2].x ||
                    c[0].y != top || c[3].y != top + 14 || c[5].y != top + 28 || c[4].text != L"99$" ||
                    c[0].ink != baseInk || c[3].ink != 0x80ff0000 || c[6].ink != 0x8000aaff)
                    return false;
            }
            if (draw({10, 20, 498, 61}, align) || !probe.drawn.empty())
                return false;
            if (!draw({10, 20, 498, 62}, align) || probe.drawn.size() != 7)
                return false;
            if (!draw({10, 20, 498, 20}, align) || !draw({10, 20, 498, 61}, align | DT_NOCLIP))
                return false;
            if (draw({-500, -100, -490, -20}, align) || !probe.drawn.empty())
                return false;
            if (!draw({-500, -100, -12, -20}, align) || probe.drawn.size() != 7 ||
                probe.drawn.front().x >= 0 || probe.drawn.front().y != -100)
                return false;
        }
    }
    return true;
}
} // namespace
namespace {
    using MakeFont = HRESULT(WINAPI *)(IDirect3DDevice9 *, int, UINT, UINT, UINT, BOOL, DWORD, DWORD, DWORD,
                                       DWORD, LPCWSTR, void **);
    using MakeSprite = HRESULT(WINAPI *)(IDirect3DDevice9 *, void **);

// The legacy D3DX font needs managed textures, which 9Ex does not offer.
// Only the hidden fixture creates an Ex device while a game is fullscreen.
HMODULE previewFontLibrary(IDirect3DDevice9 *d) {
    IDirect3DDevice9Ex *ex = nullptr;
    if (SUCCEEDED(d->QueryInterface(IID_PPV_ARGS(&ex)))) {
        ex->Release();
        return LoadLibraryExW(L"d3dx9_43.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
    return LoadLibraryExW(L"d3dx9_25.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
}

struct PreviewFonts {
    HMODULE library=nullptr;
    void *font=nullptr,*batch=nullptr;
    void reset(){
        if(batch) static_cast<IUnknown *>(batch)->Release();
        if(font) static_cast<IUnknown *>(font)->Release();
        if(library)FreeLibrary(library);
        batch=nullptr;font=nullptr;library=nullptr;
    }
    bool ready(IDirect3DDevice9 *d, int fontHeight = -16){
        if(font && batch)return true;
        library=previewFontLibrary(d);
        if(!library)return false;
        auto create=reinterpret_cast<MakeFont>(GetProcAddress(library,"D3DXCreateFontW"));
        auto sprite=reinterpret_cast<MakeSprite>(GetProcAddress(library,"D3DXCreateSprite"));
        if(create && sprite && SUCCEEDED(create(d,fontHeight,0,FW_BOLD,1,FALSE,DEFAULT_CHARSET,OUT_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,DEFAULT_PITCH,L"Arial",&font)) && SUCCEEDED(sprite(d,&batch)))return true;
        reset();return false;
    }
} preview;
}
// Exercise the real cell planner with the offline worker's entire tagged
// document. The font has a known advance so that row geometry is deterministic.
extern "C" bool st_check_translated_grid(const char *text, int length) {
    if (!text || length < 1 || length > 8192)
        return false;
    DrawTextWide methods[16]{};
    methods[15] = TableProbe::draw;
    TableProbe probe{methods};
    void *wrapper[] = {nullptr, &probe};
    void *manager[] = {nullptr, wrapper, nullptr, &probe, nullptr, nullptr};
    std::vector<int> stops;
    if (!wideLittle(manager, nullptr, text, length, {0, 0, 1024, 200}, 0, 0xffffffff, 0, &stops) ||
        stops.size() != 4 || probe.drawn.empty())
        return false;
    unsigned cells[8]{};
    for (const auto &piece : probe.drawn) {
        if (piece.y < 0 || piece.y >= 8 * 14 || piece.y % 14 || piece.x < 0)
            return false;
        int col = 0;
        while (col < 3 && piece.x >= stops[col + 1])
            ++col;
        if (col >= 3 || piece.x + int(piece.text.size()) * 8 > stops[col + 1])
            return false;
        auto &mask = cells[piece.y / 14];
        if (!(mask & (1u << col)) && piece.x != stops[col])
            return false;
        mask |= 1u << col;
    }
    for (int i = 0; i < 8; ++i) {
        if (cells[i] != (i == 0 || i % 2 ? 7u : 0u))
            return false;
    }
    return true;
}

void releasePreview(){preview.reset();}
// One captured geometry, with the caller supplying translated fixture cells.
// The display strings are never used as game data.
bool previewList(IDirect3DDevice9 *d, const char *const *cells, bool whole) {
    PreviewFonts list;
    if (!list.ready(d, 18)) {
        list.reset();
        return false;
    }
    auto table = *static_cast<void ***>(list.batch);
    auto begin = reinterpret_cast<HRESULT(WINAPI *)(void *,DWORD)>(table[8]);
    auto end = reinterpret_cast<HRESULT(WINAPI *)(void *)>(table[11]);
    bool ok = SUCCEEDED(begin(list.batch, 16));
    if (ok) {
        for (int i = 0; i < (whole ? 18 : 36); ++i) {
            if (!*cells[i])
                continue;
            LONG top = 11 + (whole ? i : i / 2) * 18;
            RECT r{i % 2 ? 292L : 16L, top, i % 2 ? 426L : 292L, top + 18};
            if (whole) r = {16, top, 382, top + 18};
            if (!paintRow(list.font, list.batch, cells[i], unsigned(strlen(cells[i])),
                          r, DT_EXPANDTABS, 0xffffffff, whole))
                ok = false;
        }
        ok = SUCCEEDED(end(list.batch)) && ok;
    }
    list.reset();
    return ok;
}
bool previewChat(IDirect3DDevice9 *d,const Frame &frame,POINT mouse,bool force,Hit &hover){
    if(!preview.ready(d))return false;
    auto batch=preview.batch;
    auto table=*static_cast<void ***>(batch);
    auto begin=reinterpret_cast<HRESULT(WINAPI *)(void *,DWORD)>(table[8]);
    auto end=reinterpret_cast<HRESULT(WINAPI *)(void *)>(table[11]);
    if(FAILED(begin(batch,16)))return false;
    void *wrapper[]={*static_cast<void ***>(preview.font),preview.font};
    void *fm[]={wrapper,nullptr,preview.font};
    auto manager=fm;
    std::array<unsigned char,25600> sample{};
    int mode=2;
    memcpy(sample.data()+fonts,&manager,4);
    memcpy(sample.data()+sprite,&batch,4);
    memcpy(sample.data()+device,&d,4);
    memcpy(sample.data()+8,&mode,4);
    if (force) {
        Frame replacement;
        replacement.entries[99].raw = "100% {ffcc00}test";
        auto &raw = replacement.entries[99].raw;
        if (replacementSlot(replacement, raw.data(), raw.size()) != 99 ||
            replacementSlot(replacement, raw.data(), raw.size() - 1) != 100)
            return false;
        replacement.entries[98].raw = raw;
        if (replacementSlot(replacement, raw.data(), raw.size()) != 100)
            return false;
    }
    int top=33;
    LONG right=44;
    bool ok=true;
    for(unsigned i=0;i<frame.entries.size();++i){
        const auto &e=frame.entries[i];
        if(e.parts.empty())continue;
        wchar_t stamp[16]{};
        swprintf_s(stamp,L"[16:36:%02u] ",9+i*2);
        Item clock;
        clock.parts.push_back({0xd0d5da,stamp});
        RECT r{44,top,740,top+20};
        LONG margin=0,width=0;
        ok=paint(sample.data(),clock,r,0xffffffff,margin)>0 && ok;
        r.left+=margin;
        ok=paint(sample.data(),e,r,0xffffffff,width)>0 && ok;
        RECT row{44,top,r.left+width,top+20};
        right=std::max(right,row.right);
        if(force ? i==1 : PtInRect(&row,mouse))hover={row,i};
        top+=20;
    }
    if(hover.slot<100)hover.rect.right=right;
    return SUCCEEDED(end(batch)) && ok;
}
bool testChatFont(IDirect3DDevice9 *d, const Frame &f) {
    if (!testDraft() || !testTableLayout())
        return false;
    auto dx = previewFontLibrary(d);
    if (!dx)
        return false;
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
        const char prompt[] = u8"\u0412\u0445\u043e\u0434";
        bool submitted = wideLittle(fm, nullptr, prompt, sizeof prompt - 1, {5, 95, 420, 120},
                                    0x140, 0xffa9c4e4, 1);
        if (submitted && SUCCEEDED(begin(batch, 16))) {
            const char *wideSample = "한글\t\t{FF0000}текст\n표\t42\tABC";
            ok = wideLittle(fm, batch, wideSample, int(strlen(wideSample)), {5, 120, 420, 190}, 0, 0xffffffff,
                            1);
            std::vector<int> stops;
            const char *tableSample = "Заголовок\t\tЦена\r\n{FF0000}긴 이름\t\t100$\r\nA\tB\t";
            if (!wideLittle(fm, batch, tableSample, int(strlen(tableSample)), {5, 200, 540, 300},
                            DT_CENTER, 0xffffffff, 1, &stops) ||
                stops.size() != 3 || stops[0] != 0 || stops[1] <= 0 || stops[2] <= stops[1])
                ok = false;
            for (int align : {0, int(DT_RIGHT), int(DT_CENTER)}) {
                std::vector<int> measured;
                if (wideLittle(fm, batch, tableSample, int(strlen(tableSample)), {5, 200, 15, 300},
                               align, 0xffffffff, 1, &measured) || !measured.empty())
                    ok = false;
                if (wideLittle(fm, batch, tableSample, int(strlen(tableSample)), {5, 200, 540, 201},
                               align | DT_BOTTOM, 0xffffffff, 1, &measured) || !measured.empty())
                    ok = false;
            }
            observeFonts(sample.data());
            int measured = 0;
            if (!drawRuns(font, nullptr, nullptr, tableSample, int(strlen(tableSample)), {}, 0, 0, 0,
                          nullptr, false, &measured) || stops.empty() || measured <= stops.back() ||
                promptWidth(200, 300, 640) != 340 || promptWidth(200, 100, 640) != 200 ||
                promptWidth(200, 601, 640) != 200 || promptWidth(200, 0, 640) != 200)
                ok = false;
            if (!testPanelRow(font, batch))
                ok = false;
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

#include "material_text.inl"
#include "../fixture/unicode.inl"
