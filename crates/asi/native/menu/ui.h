#pragma once
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d9.h>
#include <array>
#include <vector>
#include <string>
#include <memory>
#include <atomic>
#include <mutex>
#include <algorithm>
#include <cstring>

struct Run {
    unsigned color;
    const wchar_t *text;
    int len;
};
struct Message {
    unsigned slot;
    const char *raw;
    unsigned len;
    const char *original;
    const char *tagged;
    const char *joined;
    const char *display;
    const unsigned *spans;
    const Run *runs;
    unsigned count;
};
struct Part {
    unsigned color;
    std::wstring text;
};
struct Item {
    std::string raw, original, display, native, tagged, joined;
    std::wstring colored;
    std::vector<Part> parts;
    std::vector<std::pair<unsigned,std::string>> source;
};
struct RoomHover {
    RECT bounds{};
    Item item;
};
inline thread_local RoomHover roomHover;
inline std::atomic<ULONGLONG> hoverAfter{};
inline void observeHoverInput(UINT msg, WPARAM key, ULONGLONG now) {
    if (msg == WM_MOUSEWHEEL || msg == WM_MOUSEHWHEEL || msg == WM_MOUSELEAVE ||
        msg == WM_KILLFOCUS || msg == WM_CANCELMODE || (msg == WM_ACTIVATEAPP && !key) ||
        (msg == WM_KEYDOWN && (key == VK_PRIOR || key == VK_NEXT)))
        hoverAfter.store(now + 180);
}
inline bool hoverAllowed(bool focused, bool cursorVisible, POINT point, const RECT &bounds, ULONGLONG now) {
    return focused && cursorVisible && now >= hoverAfter.load() && PtInRect(&bounds, point);
}
struct Frame {
    bool external = false;
    unsigned version = 0, profile = 0, flags = 47;
    int page = 0, mode = 0, status = 0;
    std::array<Item, 100> entries;
    unsigned codePage = 0;
    int outgoingAlternative = -1;
};
struct Hit {
    RECT rect{};
    unsigned slot = 100;
};
using Snapshot = std::shared_ptr<const Frame>;
Snapshot current();
bool renderUi(IDirect3DDevice9 *, const Frame &, const Hit *, bool, bool = false, int = 0,
              bool failFontLock = false, IDirect3DSurface9 *previewTarget = nullptr, bool previewPresent = false);
bool watchUiPresent(IDirect3DDevice9 *);
void drawUiBeforePresent(IDirect3DDevice9 *);
void lostUi();
extern "C" void apply_settings(int mode, unsigned flags, unsigned profile);
